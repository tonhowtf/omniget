use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Foreground {
    pub running: bool,
    pub label: String,
    pub pid: Option<u32>,
}

#[derive(Default)]
pub struct NameCache {
    pid: Option<u32>,
    name: String,
}

fn base_name(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('-').unwrap_or(s);
    let s = s.rsplit(['/', '\\']).next().unwrap_or(s);
    let s = s.strip_suffix(".exe").unwrap_or(s);
    s.chars().take(64).collect()
}

#[cfg(target_os = "linux")]
fn name_of(pid: u32) -> Option<String> {
    let p = std::path::Path::new("/proc")
        .join(pid.to_string())
        .join("comm");
    std::fs::read_to_string(p)
        .ok()
        .map(|s| base_name(&s))
        .filter(|s| !s.is_empty())
}

#[cfg(all(unix, not(target_os = "linux")))]
fn name_of(pid: u32) -> Option<String> {
    let out = omniget_core::core::process::std_command("ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = base_name(&String::from_utf8_lossy(&out.stdout));
    (!s.is_empty()).then_some(s)
}

#[cfg(unix)]
pub fn resolve(
    fg_pgid: Option<u32>,
    shell_pid: Option<u32>,
    shell_label: &str,
    cache: &mut NameCache,
) -> Foreground {
    let Some(pgid) = fg_pgid.filter(|p| *p > 0) else {
        return Foreground {
            running: false,
            label: shell_label.to_string(),
            pid: shell_pid,
        };
    };
    if Some(pgid) == shell_pid {
        return Foreground {
            running: false,
            label: shell_label.to_string(),
            pid: shell_pid,
        };
    }
    if cache.pid != Some(pgid) {
        cache.pid = Some(pgid);
        cache.name = name_of(pgid).unwrap_or_default();
    }
    let label = if cache.name.is_empty() {
        shell_label.to_string()
    } else {
        cache.name.clone()
    };
    Foreground {
        running: label != shell_label,
        label,
        pid: Some(pgid),
    }
}

#[cfg(windows)]
pub fn resolve(
    _fg_pgid: Option<u32>,
    shell_pid: Option<u32>,
    shell_label: &str,
    cache: &mut NameCache,
) -> Foreground {
    let idle = Foreground {
        running: false,
        label: shell_label.to_string(),
        pid: shell_pid,
    };
    let Some(root) = shell_pid else { return idle };
    let Some(table) = windows_process_table() else {
        return idle;
    };
    let Some((cur, name)) = last_child(&table, root) else {
        return idle;
    };
    cache.pid = Some(cur);
    cache.name = name.clone();
    Foreground {
        running: true,
        label: name,
        pid: Some(cur),
    }
}

#[cfg(any(windows, test))]
fn last_child(table: &[(u32, u32, String)], root: u32) -> Option<(u32, String)> {
    let mut found: Option<&(u32, u32, String)> = None;
    // WHY: Windows reuses process ids, so old parent ids can point back to a child.
    for _ in 0..table.len() {
        let parent = found.map_or(root, |(pid, ..)| *pid);
        let next = table
            .iter()
            .filter(|(pid, ppid, n)| {
                *ppid == parent
                    && *pid != root
                    && !n.eq_ignore_ascii_case("conhost.exe")
                    && !n.eq_ignore_ascii_case("OpenConsole.exe")
            })
            .max_by_key(|(pid, ..)| *pid);
        match next {
            Some(next) => found = Some(next),
            None => break,
        }
    }
    found.map(|(pid, _, name)| (*pid, base_name(name)))
}

#[cfg(windows)]
fn windows_process_table() -> Option<Vec<(u32, u32, String)>> {
    let rows: Vec<_> = omniget_core::core::process::process_rows(None, false)
        .into_iter()
        .filter_map(|row| Some((row.pid, row.parent?, row.name)))
        .collect();
    (!rows.is_empty()).then_some(rows)
}

pub fn label_for(program: &str) -> String {
    base_name(program)
}

#[cfg(test)]
mod tests {
    use super::last_child;

    #[test]
    fn reused_process_ids_do_not_send_the_search_in_circles() {
        let row = |pid, parent, name: &str| (pid, parent, name.to_string());
        let table = [
            row(10, 1, "pwsh.exe"),
            row(20, 10, "conhost.exe"),
            row(30, 10, "node.exe"),
            row(40, 30, "esbuild.exe"),
        ];
        assert_eq!(last_child(&table, 10), Some((40, "esbuild".into())));
        assert_eq!(last_child(&table, 40), None);
        let circle = [
            row(10, 40, "pwsh.exe"),
            row(30, 10, "a.exe"),
            row(40, 30, "b.exe"),
        ];
        assert_eq!(last_child(&circle, 10), Some((40, "b".into())));
        let loops = [
            row(30, 10, "a.exe"),
            row(40, 30, "b.exe"),
            row(30, 40, "a.exe"),
        ];
        assert!(last_child(&loops, 10).is_some());
    }
}
