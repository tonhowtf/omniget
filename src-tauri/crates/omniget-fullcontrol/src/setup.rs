use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use omniget_core::core::access_rule::AccessRule;
use omniget_core::core::process::elevated;
use omniget_link::fullcontrol::order::{command_line, Order, BEHIND_FIREWALL, CANCELLED, RUN};
use omniget_link::fullcontrol::{folder, words, Switch, NOTICE, PROGRAM, SERVICE, SWITCH};
use windows_sys::Win32::Foundation::{
    ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_MARKED_FOR_DELETE, ERROR_SERVICE_NOT_ACTIVE,
};
use windows_sys::Win32::Security::{
    SetFileSecurityW, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, MoveFileExW, DELETE, MOVEFILE_DELAY_UNTIL_REBOOT,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService,
    CreateServiceW, DeleteService, OpenSCManagerW, OpenServiceW, QueryServiceStatus, StartServiceW,
    SC_ACTION, SC_ACTION_RESTART, SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE,
    SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_DESCRIPTION,
    SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONTROL_STOP, SERVICE_DESCRIPTIONW,
    SERVICE_ERROR_NORMAL, SERVICE_FAILURE_ACTIONSW, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STOP, SERVICE_STOPPED,
    SERVICE_WIN32_OWN_PROCESS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_RIGHT,
    MB_RTLREADING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MESSAGEBOX_STYLE,
};

use crate::firewall;
use crate::house::{Deed, DEED};
use crate::win::{done, wide, write_guarded};

const PLACE: &str = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FRFX;;;BU)";
const SECRET: &str = "O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)";
const DESCRIPTION: &str = "Lets the computers approved in OmniGet control this one from the local network, including the lock screen and administrator windows.";
const PATIENCE: Duration = Duration::from_secs(20);
const RETRY: Duration = Duration::from_millis(250);

pub fn install(args: &[String]) -> i32 {
    let Ok(order) = Order::read(args) else {
        return 1;
    };
    if !elevated() {
        return 1;
    }
    if !agreed(&order) {
        return CANCELLED;
    }
    match put_in_place(&order) {
        Ok(true) => 0,
        Ok(false) => BEHIND_FIREWALL,
        Err(e) => {
            let text = words::failure(&order.language, &e.to_string());
            show(&order.language, &text, MB_OK | MB_ICONERROR);
            1
        }
    }
}

pub fn remove() -> i32 {
    if !elevated() {
        return 1;
    }
    i32::from(leave(true).is_err())
}

fn show(language: &str, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    let side = if language.starts_with("fa") {
        MB_RTLREADING | MB_RIGHT
    } else {
        0
    };
    // SAFETY: both texts end in a zero and outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(text).as_ptr(),
            wide(words::TITLE).as_ptr(),
            style | side | MB_SETFOREGROUND | MB_TOPMOST,
        )
    }
}

fn agreed(order: &Order) -> bool {
    let question = words::question(&order.language, &order.viewers);
    let style = MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING;
    show(&order.language, &question, style) == IDYES
}

fn put_in_place(order: &Order) -> io::Result<bool> {
    let folder = folder().ok_or(io::ErrorKind::NotFound)?;
    let manager = Handle::manager(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
    if let Some(before) = manager.service(SERVICE_ALL_ACCESS)? {
        before.stop()?;
    }
    let place = AccessRule::new(PLACE)?;
    make_folder(&folder, &place)?;
    clear_leftovers(&folder);
    let (here, there) = (std::env::current_exe()?, folder.join(PROGRAM));
    if !same_file(&here, &there) {
        patiently(|| std::fs::copy(&here, &there).map(|_| ()))?;
    }
    guard(&there, &AccessRule::new(&PLACE.replace("OICI", ""))?)?;
    let deed = Deed::new(
        Deed::read(&folder),
        order.app.clone(),
        order.owner.clone(),
        order.viewers.clone(),
    )
    .map_err(io::Error::other)?;
    write_guarded(
        &folder.join(DEED),
        &AccessRule::new(SECRET)?,
        &serde_json::to_vec(&deed)?,
    )?;
    write_guarded(
        &folder.join(SWITCH),
        &AccessRule::new(&format!("{SECRET}(A;;FRFW;;;{})", order.owner))?,
        &serde_json::to_vec(&Switch::default())?,
    )?;
    let _ = std::fs::remove_file(folder.join(NOTICE));
    let open = firewall::open(&there, &order.app).is_ok();
    let service = manager.keep_service(&there)?;
    service.start()?;
    service.wait(SERVICE_RUNNING)?;
    Ok(open)
}

pub fn leave(stop: bool) -> io::Result<()> {
    let manager = Handle::manager(SC_MANAGER_CONNECT)?;
    if let Some(service) = manager.service(DELETE | SERVICE_STOP | SERVICE_QUERY_STATUS)? {
        if stop {
            service.stop()?;
        }
        // SAFETY: the handle is open with the right to delete.
        done(unsafe { DeleteService(service.0) })?;
    }
    let _ = firewall::close();
    let Some(folder) = folder() else {
        return Ok(());
    };
    for file in [DEED, SWITCH, NOTICE] {
        let _ = std::fs::remove_file(folder.join(file));
    }
    let program = folder.join(PROGRAM);
    if std::fs::remove_file(&program).is_err() && program.exists() {
        let old = folder.join(format!("{}.old", uuid::Uuid::new_v4().simple()));
        std::fs::rename(&program, &old)?;
        at_next_start(&old);
        at_next_start(&folder);
    }
    let _ = std::fs::remove_dir(&folder);
    Ok(())
}

fn at_next_start(path: &Path) {
    // SAFETY: the path ends in a zero; no new name means the file goes away.
    unsafe {
        MoveFileExW(
            wide(path).as_ptr(),
            std::ptr::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    };
}

fn clear_leftovers(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.path().extension().is_some_and(|e| e == "old") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn make_folder(folder: &Path, rule: &AccessRule) -> io::Result<()> {
    let attributes = rule.attributes();
    // SAFETY: the path ends in a zero and the attributes outlive the call.
    let made = done(unsafe { CreateDirectoryW(wide(folder).as_ptr(), &attributes) });
    match made {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => guard(folder, rule),
        made => made,
    }
}

fn guard(path: &Path, rule: &AccessRule) -> io::Result<()> {
    // SAFETY: the path ends in a zero and the rule outlives the call.
    done(unsafe {
        SetFileSecurityW(
            wide(path).as_ptr(),
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            rule.as_ptr(),
        )
    })
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let since = Instant::now();
    loop {
        match action() {
            Err(_) if since.elapsed() < PATIENCE => std::thread::sleep(RETRY),
            answer => return answer,
        }
    }
}

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to this value and is closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn is(e: &io::Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

impl Handle {
    fn new(handle: SC_HANDLE) -> io::Result<Self> {
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }

    fn manager(rights: u32) -> io::Result<Self> {
        // SAFETY: opens the services of this computer; the handle is owned at once.
        Self::new(unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), rights) })
    }

    fn service(&self, rights: u32) -> io::Result<Option<Self>> {
        // SAFETY: the name ends in a zero; the handle is owned at once.
        let opened = unsafe { OpenServiceW(self.0, wide(SERVICE).as_ptr(), rights) };
        match Self::new(opened) {
            Ok(service) => Ok(Some(service)),
            Err(e) if is(&e, ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn keep_service(&self, program: &Path) -> io::Result<Self> {
        let line = command_line(&[program.display().to_string(), RUN.into()]);
        let (line, title) = (wide(line), wide(words::TITLE));
        let service = patiently(|| match self.service(SERVICE_ALL_ACCESS)? {
            Some(service) => {
                // SAFETY: every text ends in a zero and outlives the call.
                done(unsafe {
                    ChangeServiceConfigW(
                        service.0,
                        SERVICE_WIN32_OWN_PROCESS,
                        SERVICE_AUTO_START,
                        SERVICE_ERROR_NORMAL,
                        line.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                        std::ptr::null(),
                        std::ptr::null(),
                        title.as_ptr(),
                    )
                })?;
                Ok(service)
            }
            // SAFETY: as above; the handle is owned at once.
            None => Self::new(unsafe {
                CreateServiceW(
                    self.0,
                    wide(SERVICE).as_ptr(),
                    title.as_ptr(),
                    SERVICE_ALL_ACCESS,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    line.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                )
            }),
        })?;
        service.describe();
        Ok(service)
    }

    fn describe(&self) {
        let mut text = wide(DESCRIPTION);
        let about = SERVICE_DESCRIPTIONW {
            lpDescription: text.as_mut_ptr(),
        };
        let mut again = [5_000, 30_000, 60_000].map(|wait| SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: wait,
        });
        let failures = SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 24 * 60 * 60,
            lpRebootMsg: std::ptr::null_mut(),
            lpCommand: std::ptr::null_mut(),
            cActions: again.len() as u32,
            lpsaActions: again.as_mut_ptr(),
        };
        // SAFETY: each block matches the kind of information named beside it and outlives the call.
        unsafe {
            ChangeServiceConfig2W(
                self.0,
                SERVICE_CONFIG_DESCRIPTION,
                std::ptr::from_ref(&about).cast(),
            );
            ChangeServiceConfig2W(
                self.0,
                SERVICE_CONFIG_FAILURE_ACTIONS,
                std::ptr::from_ref(&failures).cast(),
            );
        }
    }

    fn state(&self) -> io::Result<SERVICE_STATUS_CURRENT_STATE> {
        // SAFETY: the status is plain data, valid when zeroed, and a live local.
        unsafe {
            let mut status: SERVICE_STATUS = std::mem::zeroed();
            done(QueryServiceStatus(self.0, &mut status))?;
            Ok(status.dwCurrentState)
        }
    }

    fn wait(&self, wanted: SERVICE_STATUS_CURRENT_STATE) -> io::Result<()> {
        let since = Instant::now();
        while self.state()? != wanted {
            if since.elapsed() > PATIENCE {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(RETRY);
        }
        Ok(())
    }

    fn start(&self) -> io::Result<()> {
        patiently(|| {
            // SAFETY: the handle is open with the right to start and no arguments are passed.
            match done(unsafe { StartServiceW(self.0, 0, std::ptr::null()) }) {
                Err(e) if is(&e, ERROR_SERVICE_MARKED_FOR_DELETE) => Err(e),
                started => started,
            }
        })
    }

    fn stop(&self) -> io::Result<()> {
        // SAFETY: the handle is open with the right to stop and the status is a live local.
        let asked = done(unsafe {
            let mut status: SERVICE_STATUS = std::mem::zeroed();
            ControlService(self.0, SERVICE_CONTROL_STOP, &mut status)
        });
        match asked {
            Err(e) if is(&e, ERROR_SERVICE_NOT_ACTIVE) => Ok(()),
            Err(e) => Err(e),
            Ok(()) => self.wait(SERVICE_STOPPED),
        }
    }
}
