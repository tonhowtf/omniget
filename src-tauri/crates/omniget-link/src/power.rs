use crate::error::{LinkError, Result};
use crate::proto::PowerAction;

#[cfg(not(target_os = "windows"))]
async fn run(program: &str, args: &[&str]) -> Result<()> {
    let out = omniget_core::core::process::command(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(20), out)
        .await
        .map_err(|_| LinkError::Timeout(format!("{program} did not finish")))??;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    let last = text.trim().lines().last().unwrap_or("no message");
    Err(LinkError::NotAllowed(format!("{program}: {last}")))
}

#[cfg(target_os = "macos")]
pub async fn act(action: PowerAction) -> Result<()> {
    match action {
        PowerAction::Lock => tokio::task::spawn_blocking(|| {
            use omniget_core::core::desktop::{input::Injector, keys};
            let keys: Vec<_> = ["ControlLeft", "MetaLeft"]
                .iter()
                .filter_map(|code| keys::by_code(code))
                .collect();
            let q = keys::by_code("KeyQ")
                .ok_or_else(|| LinkError::Unsupported("no lock shortcut".into()))?;
            Ok(Injector::new()?.chord(&keys, q)?)
        })
        .await
        .map_err(|e| LinkError::Io(e.to_string()))?,
        PowerAction::Sleep => run("/usr/bin/pmset", &["sleepnow"]).await,
        PowerAction::SignOut => system_events("log out").await,
        PowerAction::Restart => system_events("restart").await,
        PowerAction::ShutDown => system_events("shut down").await,
    }
}

#[cfg(target_os = "macos")]
async fn system_events(verb: &str) -> Result<()> {
    let script = format!("tell application \"System Events\" to {verb}");
    run("/usr/bin/osascript", &["-e", &script]).await
}

#[cfg(target_os = "linux")]
pub async fn act(action: PowerAction) -> Result<()> {
    match action {
        PowerAction::Lock => run("loginctl", &["lock-session"]).await,
        PowerAction::SignOut => {
            let session = std::env::var("XDG_SESSION_ID")
                .map_err(|_| LinkError::Unsupported("no desktop session was found".into()))?;
            run("loginctl", &["terminate-session", &session]).await
        }
        PowerAction::Restart => run("systemctl", &["reboot"]).await,
        PowerAction::ShutDown => run("systemctl", &["poweroff"]).await,
        PowerAction::Sleep => run("systemctl", &["suspend"]).await,
    }
}

#[cfg(target_os = "windows")]
pub async fn act(action: PowerAction) -> Result<()> {
    tokio::task::spawn_blocking(move || windows_power(action))
        .await
        .map_err(|e| LinkError::Io(e.to_string()))?
}

#[cfg(target_os = "windows")]
fn windows_power(action: PowerAction) -> Result<()> {
    use windows_sys::Win32::System::Power::SetSuspendState;
    use windows_sys::Win32::System::Shutdown::{
        ExitWindowsEx, LockWorkStation, EWX_FORCEIFHUNG, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT,
        SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
    };
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    let leave = |flags| {
        // SAFETY: plain call that only takes flags; the privilege was enabled first.
        unsafe { ExitWindowsEx(flags | EWX_FORCEIFHUNG, reason) }
    };
    let done = match action {
        // SAFETY: takes no arguments.
        PowerAction::Lock => unsafe { LockWorkStation() },
        PowerAction::SignOut => leave(EWX_LOGOFF),
        PowerAction::Restart => {
            shutdown_privilege()?;
            leave(EWX_REBOOT)
        }
        PowerAction::ShutDown => {
            shutdown_privilege()?;
            leave(EWX_POWEROFF)
        }
        PowerAction::Sleep => {
            shutdown_privilege()?;
            // SAFETY: plain call that only takes flags.
            i32::from(unsafe { SetSuspendState(false, false, false) })
        }
    };
    if done != 0 {
        Ok(())
    } else {
        Err(LinkError::NotAllowed(
            std::io::Error::last_os_error().to_string(),
        ))
    }
}

#[cfg(target_os = "windows")]
fn shutdown_privilege() -> Result<()> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, LUID};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
        SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token: HANDLE = std::ptr::null_mut();
    let mut luid = LUID {
        LowPart: 0,
        HighPart: 0,
    };
    // SAFETY: the token is closed on every path and all out pointers outlive the calls.
    let ok = unsafe {
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            false
        } else {
            let found = LookupPrivilegeValueW(std::ptr::null(), SE_SHUTDOWN_NAME, &mut luid) != 0;
            let wanted = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let adjusted = found
                && AdjustTokenPrivileges(
                    token,
                    0,
                    &wanted,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) != 0
                && GetLastError() == 0;
            CloseHandle(token);
            adjusted
        }
    };
    ok.then_some(())
        .ok_or_else(|| LinkError::NotAllowed(crate::says::ACCOUNT_POWER.into()))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub async fn act(_: PowerAction) -> Result<()> {
    Err(LinkError::Unsupported("power actions".into()))
}
