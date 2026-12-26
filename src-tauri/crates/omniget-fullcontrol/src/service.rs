use std::ffi::c_void;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use omniget_link::error::{LinkError, Result};
use omniget_link::fullcontrol::porter::Porter;
use omniget_link::fullcontrol::{folder, Notice, NOTICE, PORT, SERVICE, VERSION};
use omniget_link::presence;
use omniget_link::proto::Card;
use tokio::net::TcpListener;
use tokio::sync::Notify;
use windows_sys::core::PWSTR;
use windows_sys::Win32::Foundation::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_SPECIFIC_ERROR, NO_ERROR,
};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
    SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STATUS_HANDLE, SERVICE_STOPPED,
    SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
};

use crate::house::{Deed, Home};
use crate::setup;
use crate::win::wide;

const NETWORK: u32 = 60;
const LOOK_FOR_APP: Duration = Duration::from_secs(20 * 60);
const GONE_AFTER: u32 = 3;

static STOP: LazyLock<Arc<Notify>> = LazyLock::new(Arc::default);

pub fn start() -> i32 {
    let mut name = wide(SERVICE);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: name.as_mut_ptr(),
            lpServiceProc: Some(main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: std::ptr::null_mut(),
            lpServiceProc: None,
        },
    ];
    // SAFETY: the table ends in an empty entry and outlives the call, which returns at the end.
    i32::from(unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0)
}

struct Report(SERVICE_STATUS_HANDLE);

impl Report {
    fn say(&self, state: SERVICE_STATUS_CURRENT_STATE, trouble: u32) {
        let status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state,
            dwControlsAccepted: if state == SERVICE_RUNNING {
                SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
            } else {
                0
            },
            dwWin32ExitCode: if trouble == 0 {
                NO_ERROR
            } else {
                ERROR_SERVICE_SPECIFIC_ERROR
            },
            dwServiceSpecificExitCode: trouble,
            dwCheckPoint: 0,
            dwWaitHint: if state == SERVICE_START_PENDING {
                NETWORK * 1000
            } else {
                0
            },
        };
        // SAFETY: the handle came from the registration and the status is a live local.
        unsafe { SetServiceStatus(self.0, &status) };
    }
}

unsafe extern "system" fn control(what: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
    match what {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            STOP.notify_one();
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

unsafe extern "system" fn main(_: u32, _: *mut PWSTR) {
    // SAFETY: the name ends in a zero and the handler lives as long as the program.
    let status = unsafe {
        RegisterServiceCtrlHandlerExW(wide(SERVICE).as_ptr(), Some(control), std::ptr::null())
    };
    if status.is_null() {
        return;
    }
    let report = Report(status);
    report.say(SERVICE_START_PENDING, 0);
    let served = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(LinkError::from)
        .and_then(|runtime| runtime.block_on(serve(&report)));
    report.say(SERVICE_STOPPED, u32::from(served.is_err()));
}

async fn serve(report: &Report) -> Result<()> {
    let nothing = || LinkError::NotFound("full control is not set up".into());
    let folder = folder().ok_or_else(nothing)?;
    let deed = Deed::read(&folder).ok_or_else(nothing)?;
    let identity = deed.identity()?;
    let program = std::env::current_exe()?;
    let (listener, port) = listen().await?;
    let notice = Notice {
        version: VERSION,
        app: env!("CARGO_PKG_VERSION").into(),
        pin: identity.pin.clone(),
        port,
        viewers: deed.viewers.clone(),
    };
    let card = Card {
        pin: identity.pin.clone(),
        name: omniget_core::core::peer::local_exec::hostname(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        version: notice.app.clone(),
        port,
    }
    .tidy();
    let app = deed.app.clone();
    let home = Home::new(folder.clone(), program, deed);
    let porter = Porter::new(identity, card, home)?;
    std::fs::write(folder.join(NOTICE), serde_json::to_vec(&notice)?)?;
    report.say(SERVICE_RUNNING, 0);
    tokio::select! {
        () = porter.receive(listener) => {}
        () = STOP.notified() => {}
        () = missing(&app) => {
            let _ = tokio::task::spawn_blocking(|| setup::leave(false)).await;
        }
    }
    Ok(())
}

async fn listen() -> Result<(TcpListener, u16)> {
    let mut tries = 0;
    loop {
        match presence::listen(PORT) {
            Ok(ready) => return Ok(ready),
            Err(e) if tries >= NETWORK => return Err(e),
            Err(_) => tries += 1,
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn missing(app: &Path) {
    let mut missed = 0;
    while missed < GONE_AFTER {
        tokio::time::sleep(LOOK_FOR_APP).await;
        missed = if app.is_file() { 0 } else { missed + 1 };
    }
}
