use std::process::Command;

use serde_json::Value;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_omniget-cli")
}

#[test]
fn schema_emits_valid_json_for_root_and_subcommand() {
    let out = Command::new(cli_bin())
        .arg("schema")
        .output()
        .expect("run omniget-cli schema");
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid root schema json");
    assert_eq!(v["name"], "omniget");
    assert_eq!(v["exitCodes"]["69"], "app_not_running");
    assert_eq!(v["exitCodes"]["124"], "timeout");
    assert!(v["commands"].as_array().is_some_and(|a| a.len() >= 15));

    let sub = Command::new(cli_bin())
        .args(["schema", "queue", "wait"])
        .output()
        .expect("run omniget-cli schema queue wait");
    assert_eq!(sub.status.code(), Some(0));
    let sv: Value = serde_json::from_slice(&sub.stdout).expect("valid subcommand schema json");
    assert_eq!(sv["name"], "wait");
}

#[test]
fn usage_error_with_json_exits_2_and_writes_envelope_to_stderr_only() {
    let out = Command::new(cli_bin())
        .args(["--json", "definitely-not-a-subcommand"])
        .output()
        .expect("run omniget-cli usage error");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        out.stdout.is_empty(),
        "stdout must stay empty on usage error: {:?}",
        String::from_utf8_lossy(&out.stdout)
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    let v: Value = serde_json::from_str(stderr.trim()).expect("stderr must be json envelope");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "ERR_USAGE");
}

#[test]
fn bridge_commands_exit_69_with_stderr_json_envelope_when_app_not_running() {
    let cases: &[&[&str]] = &[
        &["--json", "queue", "list"],
        &["--json", "company", "list"],
        &["--json", "audit"],
        &["--json", "wmb", "status"],
        &["--json", "agentkit", "search", "lint"],
    ];
    for args in cases {
        let out = Command::new(cli_bin())
            .args(*args)
            .env("OMNIGET_NO_LAUNCH", "1")
            .env("OMNIGET_BRIDGE_URL", "http://127.0.0.1:1")
            .env("OMNIGET_TOKEN", "test-token")
            .output()
            .expect("run bridge command");
        assert_eq!(
            out.status.code(),
            Some(69),
            "expected exit 69 for {:?}, got {:?}, stderr={}",
            args,
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stdout.is_empty(),
            "stdout must stay empty on AppNotRunning for {:?}: {}",
            args,
            String::from_utf8_lossy(&out.stdout)
        );
        let stderr = String::from_utf8(out.stderr).unwrap();
        let line = stderr.lines().last().unwrap_or("");
        let v: Value = serde_json::from_str(line).unwrap_or_else(|e| {
            panic!("invalid stderr json for {:?}: {e} (stderr={stderr})", args)
        });
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "ERR_APP_NOT_RUNNING");
    }
}

#[test]
fn tool_list_falls_back_to_bundled_catalog_offline() {
    let out = Command::new(cli_bin())
        .args(["--json", "tool", "--list"])
        .env("OMNIGET_NO_LAUNCH", "1")
        .env("OMNIGET_BRIDGE_URL", "http://127.0.0.1:1")
        .output()
        .expect("run offline tool --list");
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid offline tool list json");
    assert_eq!(v["offline"], true);
    let tools = v["tools"].as_array().expect("tools array");
    assert!(tools.iter().any(|t| t["name"] == "dev_ports"));
}

#[test]
fn batch_empty_file_in_json_mode_emits_valid_zero_summary() {
    let tmp = std::env::temp_dir().join(format!("omniget-empty-batch-{}.txt", std::process::id()));
    std::fs::write(&tmp, "# comment only\n\n").unwrap();
    let out = Command::new(cli_bin())
        .args(["--json", "batch", tmp.to_str().unwrap()])
        .output()
        .expect("run empty batch");
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid batch json");
    assert_eq!(v["total"], 0);
    assert_eq!(v["success"], 0);
    assert_eq!(v["failed"], 0);
}

#[test]
fn convert_missing_file_fails_fast_with_json_envelope_on_stderr() {
    let out = Command::new(cli_bin())
        .args([
            "--json",
            "convert",
            "/nonexistent-omniget-test-file.png",
            "--to",
            "jpg",
        ])
        .output()
        .expect("run convert on missing file");
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8(out.stderr).unwrap();
    let v: Value = serde_json::from_str(stderr.trim()).expect("valid stderr json");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "ERR_RUNTIME");
}

#[test]
fn doctor_json_includes_bridge_and_tools() {
    let out = Command::new(cli_bin())
        .args(["--json", "doctor"])
        .env("OMNIGET_BRIDGE_URL", "http://127.0.0.1:1")
        .output()
        .expect("run doctor --json");
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid doctor json");
    assert!(v["bridge"]["running"].is_boolean());
    assert!(v["tools"]["yt_dlp"]["found"].is_boolean());
    assert!(v["tools"]["ffmpeg"]["found"].is_boolean());
}

#[test]
fn queue_wait_timeout_exits_124_with_valid_json_stdout_and_empty_stderr() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock bridge");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        while !stop_srv.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            if stop_srv.load(Ordering::Relaxed) {
                break;
            }
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.starts_with("GET /v1/state") {
                r#"{"ok":true}"#
            } else {
                r#"[{"id":42,"title":"active","status":{"type":"Downloading"}}]"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let out = Command::new(cli_bin())
        .args(["--json", "queue", "wait", "42", "--timeout", "0"])
        .env("OMNIGET_NO_LAUNCH", "1")
        .env("OMNIGET_BRIDGE_URL", format!("http://127.0.0.1:{port}"))
        .env("OMNIGET_TOKEN", "test-token")
        .output()
        .expect("run queue wait timeout");

    stop.store(true, Ordering::Relaxed);
    let _ = std::net::TcpStream::connect(("127.0.0.1", port));
    let _ = handle.join();

    assert_eq!(
        out.status.code(),
        Some(124),
        "expected exit 124, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "stderr must stay empty on silent timeout exit: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid queue wait json");
    assert_eq!(v["allTerminal"], false);
    assert_eq!(v["timedOut"], true);
}
