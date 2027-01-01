use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader as StdBufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde_json::{json, Value};
use sysinfo::System;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use super::types::{ExecRequest, PeerError};

const DEFAULT_SHELL_TIMEOUT_SECS: u64 = 30;
const MAX_SHELL_TIMEOUT_SECS: u64 = 120;
const DEFAULT_MAX_BYTES: usize = 32 * 1024;
const MAX_INLINE_BYTES: usize = 256 * 1024;
const MAX_SPILL_BYTES: usize = 4 * 1024 * 1024;
const MAX_SPILL_FILES: usize = 32;
const MAX_READ_BYTES: usize = 512 * 1024;
const MAX_WRITE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CLIPBOARD_BYTES: usize = 256 * 1024;
const MAX_LS_ENTRIES: usize = 200;
const MAX_ENV_VARS: usize = 32;
const MAX_ENV_VAL_BYTES: usize = 16 * 1024;
const MEM_CACHE_TTL: Duration = Duration::from_secs(2);

struct StaticMachineInfo {
    hostname: String,
    cpus: usize,
    total_memory_mb: u64,
    home_dir: Option<String>,
}

fn static_machine_info() -> &'static StaticMachineInfo {
    static INFO: OnceLock<StaticMachineInfo> = OnceLock::new();
    INFO.get_or_init(|| {
        let mut sys = System::new();
        sys.refresh_memory();
        let hostname = System::host_name()
            .filter(|h| !h.trim().is_empty())
            .unwrap_or_else(|| "unknown-host".into());
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        StaticMachineInfo {
            hostname,
            cpus,
            total_memory_mb: sys.total_memory() / (1024 * 1024),
            home_dir: dirs::home_dir().map(|p| p.display().to_string()),
        }
    })
}

fn cached_available_memory_mb() -> u64 {
    static CACHE: OnceLock<Mutex<(Instant, u64, System)>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| {
        let mut sys = System::new();
        sys.refresh_memory();
        let avail = sys.available_memory() / (1024 * 1024);
        Mutex::new((Instant::now(), avail, sys))
    });
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    if guard.0.elapsed() >= MEM_CACHE_TTL {
        guard.2.refresh_memory();
        guard.1 = guard.2.available_memory() / (1024 * 1024);
        guard.0 = Instant::now();
    }
    guard.1
}

fn track_spill_file(path: PathBuf) {
    static SPILLS: OnceLock<Mutex<VecDeque<PathBuf>>> = OnceLock::new();
    let lock = SPILLS.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_SPILL_FILES)));
    let evicted = {
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back(path);
        let mut old = Vec::new();
        while q.len() > MAX_SPILL_FILES {
            if let Some(p) = q.pop_front() {
                old.push(p);
            }
        }
        old
    };
    for p in evicted {
        let _ = std::fs::remove_file(p);
    }
}

pub fn hostname() -> String {
    static_machine_info().hostname.clone()
}

pub fn machine_info() -> Value {
    let info = static_machine_info();
    json!({
        "hostname": info.hostname,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cpus": info.cpus,
        "totalMemoryMb": info.total_memory_mb,
        "availableMemoryMb": cached_available_memory_mb(),
        "homeDir": info.home_dir,
        "version": env!("CARGO_PKG_VERSION"),
    })
}

fn expand_home(raw: &str) -> Result<PathBuf, PeerError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PeerError::InvalidInput("path is required".into()));
    }
    if trimmed.contains('\0') {
        return Err(PeerError::InvalidInput("path contains NUL byte".into()));
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        let home =
            dirs::home_dir().ok_or_else(|| PeerError::Io("home directory unavailable".into()))?;
        Ok(home.join(rest))
    } else if trimmed == "~" {
        dirs::home_dir().ok_or_else(|| PeerError::Io("home directory unavailable".into()))
    } else {
        Ok(PathBuf::from(trimmed))
    }
}

struct BoundedCapture {
    text: String,
    total_bytes: usize,
    truncated: bool,
    spill_path: Option<String>,
}

async fn read_stream_bounded<R: AsyncRead + Unpin>(
    mut reader: R,
    inline_cap: usize,
    spill_prefix: &str,
) -> Result<BoundedCapture, PeerError> {
    let mut buf = Vec::with_capacity(8192);
    let mut chunk = [0u8; 8192];
    let mut total = 0usize;
    let mut truncated = false;
    let mut spill_file: Option<(PathBuf, tokio::fs::File, usize)> = None;

    loop {
        let n = reader
            .read(&mut chunk)
            .await
            .map_err(|e| PeerError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n);
        let slice = &chunk[..n];
        if buf.len() < inline_cap {
            let take = (inline_cap - buf.len()).min(n);
            buf.extend_from_slice(&slice[..take]);
            if take < n {
                truncated = true;
            }
        } else {
            truncated = true;
        }
        if truncated && spill_file.is_none() {
            let p = std::env::temp_dir().join(format!(
                "omniget-peer-{spill_prefix}-{}.log",
                uuid::Uuid::new_v4().simple()
            ));
            if let Ok(mut f) = tokio::fs::File::create(&p).await {
                let _ = f.write_all(&buf).await;
                let written = buf.len();
                let extra_start = if total >= n {
                    let prev = total - n;
                    inline_cap.saturating_sub(prev).min(n)
                } else {
                    0
                };
                let rest = &slice[extra_start..];
                let to_write = rest.len().min(MAX_SPILL_BYTES.saturating_sub(written));
                if to_write > 0 {
                    let _ = f.write_all(&rest[..to_write]).await;
                }
                spill_file = Some((p, f, written + to_write));
            }
        } else if let Some((_, ref mut f, ref mut written)) = spill_file {
            if *written < MAX_SPILL_BYTES {
                let to_write = n.min(MAX_SPILL_BYTES - *written);
                let _ = f.write_all(&slice[..to_write]).await;
                *written += to_write;
            }
        }
    }

    let spill_path = if let Some((p, mut f, _)) = spill_file {
        let _ = f.flush().await;
        let display = p.display().to_string();
        track_spill_file(p);
        Some(display)
    } else {
        None
    };

    Ok(BoundedCapture {
        text: String::from_utf8_lossy(&buf).into_owned(),
        total_bytes: total,
        truncated,
        spill_path,
    })
}

fn validate_env(env: &HashMap<String, String>) -> Result<(), PeerError> {
    if env.len() > MAX_ENV_VARS {
        return Err(PeerError::InvalidInput(format!(
            "env exceeds maximum of {MAX_ENV_VARS} variables"
        )));
    }
    for (k, v) in env {
        if k.is_empty() || k.len() > 128 || k.contains('=') || k.contains('\0') {
            return Err(PeerError::InvalidInput(format!("invalid env key {k:?}")));
        }
        if v.len() > MAX_ENV_VAL_BYTES || v.contains('\0') {
            return Err(PeerError::InvalidInput(format!(
                "invalid env value for {k:?}"
            )));
        }
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn line_for_cmd(command: &str) -> String {
    format!("\"chcp 65001>nul & {command}\"")
}

pub async fn run_shell(
    command: &str,
    cwd: Option<&str>,
    timeout_secs: Option<u64>,
    max_bytes: Option<usize>,
) -> Result<Value, PeerError> {
    run_shell_with_cancel(command, cwd, None, timeout_secs, max_bytes, None).await
}

pub async fn run_shell_with_cancel(
    command: &str,
    cwd: Option<&str>,
    env: Option<&HashMap<String, String>>,
    timeout_secs: Option<u64>,
    max_bytes: Option<usize>,
    cancel: Option<CancellationToken>,
) -> Result<Value, PeerError> {
    if cancel.as_ref().is_some_and(CancellationToken::is_cancelled) {
        return Err(PeerError::KillSwitchActive(
            "command cancelled by kill switch".into(),
        ));
    }
    let cmd_str = command.trim();
    if cmd_str.is_empty() {
        return Err(PeerError::InvalidInput("command is required".into()));
    }
    if cmd_str.len() > 64 * 1024 {
        return Err(PeerError::InvalidInput("command exceeds 64 KiB".into()));
    }
    if let Some(vars) = env {
        validate_env(vars)?;
    }
    let timeout = Duration::from_secs(
        timeout_secs
            .unwrap_or(DEFAULT_SHELL_TIMEOUT_SECS)
            .clamp(1, MAX_SHELL_TIMEOUT_SECS),
    );
    let cap = max_bytes
        .unwrap_or(DEFAULT_MAX_BYTES)
        .clamp(1024, MAX_INLINE_BYTES);

    #[cfg(windows)]
    let mut cmd = {
        let mut c = crate::core::process::command("cmd");
        c.args(["/D", "/S", "/C"]).raw_arg(line_for_cmd(cmd_str));
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        let mut c = crate::core::process::command(shell);
        c.args(["-c", cmd_str]);
        #[cfg(unix)]
        c.process_group(0);
        c
    };

    if let Some(dir) = cwd.filter(|d| !d.trim().is_empty()) {
        let resolved = expand_home(dir)?;
        if !resolved.is_dir() {
            return Err(PeerError::InvalidInput(format!(
                "cwd is not a directory: {}",
                resolved.display()
            )));
        }
        cmd.current_dir(resolved);
    }
    if let Some(vars) = env {
        cmd.envs(vars);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let start = Instant::now();
    crate::core::process::suspend_on_spawn(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| PeerError::Io(format!("spawn shell: {e}")))?;
    let mut tree = crate::core::process::ProcessTreeGuard::new(&child)
        .map_err(|e| PeerError::Io(format!("spawn shell: {e}")))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| PeerError::Io("missing stdout pipe".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| PeerError::Io("missing stderr pipe".into()))?;

    let out_task = tokio::spawn(read_stream_bounded(stdout, cap, "stdout"));
    let err_task = tokio::spawn(read_stream_bounded(stderr, cap, "stderr"));

    let status = tokio::select! {
        res = child.wait() => match res {
            Ok(s) => s,
            Err(e) => {
                tree.terminate();
                out_task.abort();
                err_task.abort();
                return Err(PeerError::Io(format!("wait shell: {e}")));
            }
        },
        _ = tokio::time::sleep(timeout) => {
            tree.terminate();
            out_task.abort();
            err_task.abort();
            return Err(PeerError::Timeout(format!(
                "command timed out after {}s",
                timeout.as_secs()
            )));
        }
        _ = async {
            if let Some(tok) = &cancel {
                tok.cancelled().await;
            } else {
                std::future::pending::<()>().await;
            }
        } => {
            tree.terminate();
            out_task.abort();
            err_task.abort();
            return Err(PeerError::KillSwitchActive(
                "command aborted by kill switch on target computer".into(),
            ));
        }
    };
    tree.release();

    let out = match tokio::time::timeout(Duration::from_secs(2), out_task).await {
        Ok(Ok(Ok(c))) => c,
        Ok(Ok(Err(e))) => return Err(e),
        Ok(Err(e)) => return Err(PeerError::Io(e.to_string())),
        Err(_) => BoundedCapture {
            text: String::new(),
            total_bytes: 0,
            truncated: true,
            spill_path: None,
        },
    };
    let err = match tokio::time::timeout(Duration::from_secs(2), err_task).await {
        Ok(Ok(Ok(c))) => c,
        Ok(Ok(Err(e))) => return Err(e),
        Ok(Err(e)) => return Err(PeerError::Io(e.to_string())),
        Err(_) => BoundedCapture {
            text: String::new(),
            total_bytes: 0,
            truncated: true,
            spill_path: None,
        },
    };

    Ok(json!({
        "ok": status.success(),
        "exitCode": status.code(),
        "stdout": out.text,
        "stderr": err.text,
        "stdoutBytes": out.total_bytes,
        "stderrBytes": err.total_bytes,
        "truncated": out.truncated || err.truncated,
        "stdoutSpillPath": out.spill_path,
        "stderrSpillPath": err.spill_path,
        "elapsedMs": start.elapsed().as_millis() as u64,
        "untrusted": true,
    }))
}

pub async fn read_file(
    raw_path: &str,
    offset: Option<usize>,
    limit: Option<usize>,
    max_bytes: Option<usize>,
) -> Result<Value, PeerError> {
    let path = expand_home(raw_path)?;
    let cap = max_bytes.unwrap_or(64 * 1024).clamp(1024, MAX_READ_BYTES);
    let skip = offset.unwrap_or(0);
    let max_lines = limit.unwrap_or(400).clamp(1, 5000);

    tokio::task::spawn_blocking(move || {
        let meta = std::fs::metadata(&path)
            .map_err(|e| PeerError::Io(format!("{}: {e}", path.display())))?;
        if !meta.is_file() {
            return Err(PeerError::InvalidInput(format!(
                "{} is not a file",
                path.display()
            )));
        }
        let file = std::fs::File::open(&path)
            .map_err(|e| PeerError::Io(format!("{}: {e}", path.display())))?;
        if skip == 0 && (meta.len() as usize) <= cap {
            use std::io::Read;
            let mut raw = Vec::with_capacity(meta.len() as usize);
            file.take((cap + 1) as u64)
                .read_to_end(&mut raw)
                .map_err(|e| PeerError::Io(e.to_string()))?;
            if raw.contains(&0) {
                return Err(PeerError::InvalidInput(format!(
                    "{} appears to be a binary file",
                    path.display()
                )));
            }
            let mut truncated = raw.len() > cap;
            let mut cut_at = raw.len().min(cap);
            let mut lines_count = 0usize;
            let mut pos = 0usize;
            while pos < cut_at {
                if lines_count >= max_lines {
                    cut_at = pos;
                    truncated = true;
                    break;
                }
                let next_nl = raw[pos..cut_at].iter().position(|&b| b == b'\n');
                pos = match next_nl {
                    Some(rel) => pos + rel + 1,
                    None => cut_at,
                };
                lines_count += 1;
            }
            raw.truncate(cut_at);
            let out = match String::from_utf8(raw) {
                Ok(s) => s,
                Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
            };
            return Ok(json!({
                "path": path.display().to_string(),
                "sizeBytes": meta.len(),
                "offset": 0,
                "linesReturned": lines_count,
                "truncated": truncated,
                "content": out,
                "untrusted": true,
            }));
        }
        let mut reader = StdBufReader::with_capacity(64 * 1024, file);
        let mut line = Vec::with_capacity(256);
        let mut out = String::new();
        let mut line_no = 0usize;
        let mut returned_lines = 0usize;
        let mut truncated = false;

        loop {
            line.clear();
            let n = std::io::Read::take(&mut reader, MAX_READ_BYTES as u64 + 1)
                .read_until(b'\n', &mut line)
                .map_err(|e| PeerError::Io(e.to_string()))?;
            if n == 0 {
                break;
            }
            if n > MAX_READ_BYTES {
                truncated = true;
                break;
            }
            if line.contains(&0) {
                return Err(PeerError::InvalidInput(format!(
                    "{} appears to be a binary file",
                    path.display()
                )));
            }
            if line_no < skip {
                line_no += 1;
                continue;
            }
            if returned_lines >= max_lines || out.len() + line.len() > cap {
                truncated = true;
                break;
            }
            match std::str::from_utf8(&line) {
                Ok(s) => out.push_str(s),
                Err(_) => out.push_str(&String::from_utf8_lossy(&line)),
            }
            line_no += 1;
            returned_lines += 1;
        }

        Ok(json!({
            "path": path.display().to_string(),
            "sizeBytes": meta.len(),
            "offset": skip,
            "linesReturned": returned_lines,
            "truncated": truncated,
            "content": out,
            "untrusted": true,
        }))
    })
    .await
    .map_err(|e| PeerError::Io(e.to_string()))?
}

pub async fn write_file(
    raw_path: &str,
    content: &str,
    create_parents: bool,
) -> Result<Value, PeerError> {
    if content.len() > MAX_WRITE_BYTES {
        return Err(PeerError::InvalidInput(format!(
            "content exceeds {} bytes",
            MAX_WRITE_BYTES
        )));
    }
    let path = expand_home(raw_path)?;
    if let Some(parent) = path.parent() {
        if create_parents {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| PeerError::Io(e.to_string()))?;
        } else if !parent.is_dir() {
            return Err(PeerError::InvalidInput(format!(
                "parent directory does not exist: {}",
                parent.display()
            )));
        }
    }
    let tmp = sibling_tmp(&path);
    tokio::fs::write(&tmp, content.as_bytes())
        .await
        .map_err(|e| PeerError::Io(e.to_string()))?;
    tokio::fs::rename(&tmp, &path).await.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        PeerError::Io(e.to_string())
    })?;
    Ok(json!({
        "ok": true,
        "path": path.display().to_string(),
        "bytesWritten": content.len(),
    }))
}

fn sibling_tmp(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp_name = format!(".{name}.omniget.{}.tmp", uuid::Uuid::new_v4().simple());
    path.with_file_name(tmp_name)
}

pub async fn list_dir(raw_path: &str, limit: Option<usize>) -> Result<Value, PeerError> {
    let path = expand_home(raw_path)?;
    let cap = limit.unwrap_or(100).clamp(1, MAX_LS_ENTRIES);
    let mut rd = tokio::fs::read_dir(&path)
        .await
        .map_err(|e| PeerError::Io(format!("{}: {e}", path.display())))?;
    let mut entries = Vec::new();
    let mut total = 0usize;
    let mut truncated = false;
    while let Some(ent) = rd
        .next_entry()
        .await
        .map_err(|e| PeerError::Io(e.to_string()))?
    {
        total += 1;
        if entries.len() >= cap {
            truncated = true;
            continue;
        }
        let meta = ent.metadata().await.ok();
        let kind = meta
            .as_ref()
            .map(|m| {
                if m.is_dir() {
                    "dir"
                } else if m.is_symlink() {
                    "symlink"
                } else {
                    "file"
                }
            })
            .unwrap_or("unknown");
        let modified_ms = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64);
        entries.push(json!({
            "name": ent.file_name().to_string_lossy().into_owned(),
            "kind": kind,
            "sizeBytes": meta.as_ref().map(|m| m.len()),
            "modifiedMs": modified_ms,
        }));
    }
    entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({
        "path": path.display().to_string(),
        "entries": entries,
        "total": total,
        "truncated": truncated,
        "untrusted": true,
    }))
}

#[cfg(windows)]
pub async fn clipboard_get() -> Result<Value, PeerError> {
    let text = crate::core::clipboard::with_clipboard(|clipboard| match clipboard.get_text() {
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        other => other,
    })
    .await
    .map_err(|e| PeerError::Io(e.to_string()))?;
    let total = text.len();
    let mut end = total.min(MAX_CLIPBOARD_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Ok(json!({
        "text": &text[..end],
        "bytes": total,
        "truncated": end < total,
        "untrusted": true,
    }))
}

#[cfg(not(windows))]
pub async fn clipboard_get() -> Result<Value, PeerError> {
    #[cfg(target_os = "macos")]
    let mut cmd = crate::core::process::command("pbpaste");
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = crate::core::process::command("sh");
        c.args([
            "-c",
            "if command -v wl-paste >/dev/null 2>&1; then wl-paste -n; elif command -v xclip >/dev/null 2>&1; then xclip -o -selection clipboard; else xsel --clipboard --output; fi",
        ]);
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| PeerError::Io(format!("clipboard_get spawn: {e}")))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| PeerError::Io("clipboard stdout missing".into()))?;
    let reader = tokio::spawn(read_stream_bounded(stdout, MAX_CLIPBOARD_BYTES, "clip"));
    let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .map_err(|_| PeerError::Timeout("clipboard_get timed out".into()))?
        .map_err(|e| PeerError::Io(e.to_string()))?;
    if !status.success() {
        return Err(PeerError::Io("clipboard_get failed".into()));
    }
    let cap = reader.await.map_err(|e| PeerError::Io(e.to_string()))??;
    Ok(json!({
        "text": cap.text,
        "bytes": cap.total_bytes,
        "truncated": cap.truncated,
        "untrusted": true,
    }))
}

pub async fn clipboard_set(text: &str) -> Result<Value, PeerError> {
    if text.len() > MAX_CLIPBOARD_BYTES {
        return Err(PeerError::InvalidInput(format!(
            "clipboard text exceeds {} bytes",
            MAX_CLIPBOARD_BYTES
        )));
    }
    put_clipboard(text).await?;
    Ok(json!({ "ok": true, "bytes": text.len() }))
}

#[cfg(windows)]
async fn put_clipboard(text: &str) -> Result<(), PeerError> {
    let text = text.to_string();
    crate::core::clipboard::with_clipboard(move |clipboard| clipboard.set_text(text))
        .await
        .map_err(|e| PeerError::Io(e.to_string()))
}

#[cfg(not(windows))]
async fn put_clipboard(text: &str) -> Result<(), PeerError> {
    #[cfg(target_os = "macos")]
    let mut cmd = crate::core::process::command("pbcopy");
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = crate::core::process::command("sh");
        c.args([
            "-c",
            "if command -v wl-copy >/dev/null 2>&1; then wl-copy; elif command -v xclip >/dev/null 2>&1; then xclip -selection clipboard; else xsel --clipboard --input; fi",
        ]);
        c
    };

    cmd.stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| PeerError::Io(format!("clipboard_set spawn: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .await
            .map_err(|e| PeerError::Io(e.to_string()))?;
        let _ = stdin.shutdown().await;
    }
    let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .map_err(|_| PeerError::Timeout("clipboard_set timed out".into()))?
        .map_err(|e| PeerError::Io(e.to_string()))?;
    if !status.success() {
        return Err(PeerError::Io("clipboard_set failed".into()));
    }
    Ok(())
}

pub async fn execute_local(req: &ExecRequest) -> Result<Value, PeerError> {
    execute_local_cancellable(req, None).await
}

pub async fn execute_local_cancellable(
    req: &ExecRequest,
    cancel: Option<CancellationToken>,
) -> Result<Value, PeerError> {
    match req.op.as_str() {
        "info" => Ok(machine_info()),
        "shell" => {
            let cmd = req.command.as_deref().ok_or_else(|| {
                PeerError::InvalidInput("command is required for op=shell".into())
            })?;
            run_shell_with_cancel(
                cmd,
                req.cwd.as_deref(),
                req.env.as_ref(),
                req.timeout_secs,
                req.max_bytes,
                cancel,
            )
            .await
        }
        "read" => {
            let path = req
                .path
                .as_deref()
                .ok_or_else(|| PeerError::InvalidInput("path is required for op=read".into()))?;
            read_file(path, req.offset, req.limit, req.max_bytes).await
        }
        "write" => {
            let path = req
                .path
                .as_deref()
                .ok_or_else(|| PeerError::InvalidInput("path is required for op=write".into()))?;
            let content = req.content.as_deref().ok_or_else(|| {
                PeerError::InvalidInput("content is required for op=write".into())
            })?;
            write_file(path, content, req.create_parents.unwrap_or(false)).await
        }
        "ls" => {
            let path = req.path.as_deref().unwrap_or("~");
            list_dir(path, req.limit).await
        }
        "clipboard_get" => clipboard_get().await,
        "clipboard_set" => {
            let text = req.text.as_deref().ok_or_else(|| {
                PeerError::InvalidInput("text is required for op=clipboard_set".into())
            })?;
            clipboard_set(text).await
        }
        other => Err(PeerError::InvalidInput(format!(
            "unknown exec op {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // WHY: cmd has no sleep, and timeout refuses to run without a console.
    const WAIT_30S: &str = if cfg!(windows) {
        "ping -n 31 127.0.0.1 >nul"
    } else {
        "sleep 30"
    };

    #[test]
    fn quotes_reach_cmd_as_they_were_written() {
        assert_eq!(
            line_for_cmd(r#"type "C:\My Files\a.txt" & echo "done""#),
            r#""chcp 65001>nul & type "C:\My Files\a.txt" & echo "done"""#
        );
    }

    #[tokio::test]
    async fn file_read_write_ls_and_binary_guard() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested").join("hello.txt");
        let w = write_file(&file.display().to_string(), "line1\nline2\nline3\n", true)
            .await
            .unwrap();
        assert_eq!(w["ok"], true);

        let r = read_file(&file.display().to_string(), Some(1), Some(1), None)
            .await
            .unwrap();
        assert_eq!(r["content"], "line2\n");
        assert_eq!(r["truncated"], true);

        let listed = list_dir(&dir.path().display().to_string(), None)
            .await
            .unwrap();
        assert_eq!(listed["total"], 1);

        let bin = dir.path().join("bin.dat");
        std::fs::write(&bin, [0u8, 1, 2, 3]).unwrap();
        assert!(matches!(
            read_file(&bin.display().to_string(), None, None, None).await,
            Err(PeerError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn shell_runs_and_enforces_timeout_and_truncation() {
        let res = run_shell("echo hello-peer", None, Some(10), None)
            .await
            .unwrap();
        assert_eq!(res["ok"], true);
        assert!(res["stdout"].as_str().unwrap().contains("hello-peer"));
        assert_eq!(res["untrusted"], true);

        let timed = run_shell(WAIT_30S, None, Some(1), None).await;
        assert!(matches!(timed, Err(PeerError::Timeout(_))));
    }

    #[test]
    fn rejects_nul_in_path() {
        assert!(matches!(
            expand_home("/tmp/bad\0path"),
            Err(PeerError::InvalidInput(_))
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_dropped_request_takes_everything_it_started_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let late = dir.path().join("late");
        let command = format!("(sleep 1; touch '{}') & sleep 30", late.display());
        let run = run_shell_with_cancel(&command, None, None, Some(30), None, None);
        assert!(tokio::time::timeout(Duration::from_millis(400), run)
            .await
            .is_err());
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!late.exists(), "a child of the command kept running");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_a_finished_command_left_running_stays() {
        let dir = tempfile::tempdir().unwrap();
        let later = dir.path().join("later");
        let command = format!(
            "(sleep 0.5; touch '{}') >/dev/null 2>&1 & echo started",
            later.display()
        );
        let out = run_shell_with_cancel(&command, None, None, Some(10), None, None)
            .await
            .unwrap();
        assert_eq!(out["stdout"].as_str().map(str::trim), Some("started"));
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert!(later.exists(), "the program it opened was closed");
    }

    #[tokio::test]
    async fn shell_supports_env_and_cancels_inflight_command_quickly() {
        let mut env = HashMap::new();
        env.insert("OMNIGET_TEST_VAR".into(), "lan-99".into());
        let print_var = if cfg!(windows) {
            "echo %OMNIGET_TEST_VAR%"
        } else {
            "printf %s \"$OMNIGET_TEST_VAR\""
        };
        let res = run_shell_with_cancel(print_var, None, Some(&env), Some(5), None, None)
            .await
            .unwrap();
        assert_eq!(res["stdout"].as_str().unwrap().trim(), "lan-99");

        let token = CancellationToken::new();
        let stopper = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            stopper.cancel();
        });
        let start = Instant::now();
        let aborted =
            run_shell_with_cancel(WAIT_30S, None, None, Some(30), None, Some(token)).await;
        assert!(matches!(aborted, Err(PeerError::KillSwitchActive(_))));
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "cancellation took {:?}",
            start.elapsed()
        );
    }
}
