use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::access_rule::AccessRule;
use omniget_core::core::app_launch::AUTOSTART_FLAG;
use omniget_core::core::peer::identity::Identity;
use omniget_core::core::process::sid_of;
use omniget_link::book::{decode, encode};
use omniget_link::error::{LinkError, Result};
use omniget_link::fullcontrol::order::{command_line, DESK};
use omniget_link::fullcontrol::porter::House;
use omniget_link::fullcontrol::{read, Switch, Viewer, SWITCH};
use omniget_link::says;
use omniget_link::wire::{trusted, Frames};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_DWORD,
    REG_OPTION_NON_VOLATILE,
};
use windows_sys::Win32::System::Threading::ResumeThread;

use crate::sessions;
use crate::win::{done, owned, wide};

pub const DEED: &str = "service.json";
const COMES_IN: Duration = Duration::from_secs(10);
const FRESH: Duration = Duration::from_millis(400);
const TORN: Duration = Duration::from_secs(2);
const PRESSED: Duration = Duration::from_millis(1200);
const POLICY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
const MAY_PRESS: &str = "SoftwareSASGeneration";
const SERVICES_MAY: u32 = 1;

#[derive(Clone, Serialize, Deserialize)]
pub struct Deed {
    seed: String,
    certificate: String,
    pub app: PathBuf,
    pub owner: String,
    pub viewers: Vec<Viewer>,
}

impl Deed {
    pub fn new(
        before: Option<Self>,
        app: PathBuf,
        owner: String,
        viewers: Vec<Viewer>,
    ) -> Result<Self> {
        let known = before.filter(|b| b.identity().is_ok());
        let (seed, certificate) = match known {
            Some(before) => (before.seed, before.certificate),
            None => {
                let (seed, identity) =
                    Identity::generate().map_err(|e| LinkError::Io(e.to_string()))?;
                (encode(&seed), encode(&identity.cert_der))
            }
        };
        Ok(Self {
            seed,
            certificate,
            app,
            owner,
            viewers,
        })
    }

    pub fn read(folder: &Path) -> Option<Self> {
        read(&folder.join(DEED))
    }

    pub fn identity(&self) -> Result<Identity> {
        let seed: [u8; 32] = decode(&self.seed)?
            .try_into()
            .map_err(|_| LinkError::Invalid("the key is not whole".into()))?;
        Identity::restore(&seed, decode(&self.certificate)?)
            .map_err(|e| LinkError::Io(e.to_string()))
    }
}

struct Lookout {
    looked: Option<Instant>,
    whole: Option<Instant>,
    switch: Switch,
    installed: bool,
    running: bool,
}

impl Lookout {
    fn answer(&self, pin: &str) -> std::result::Result<(), &'static str> {
        if !self.installed {
            return Err(says::REFUSED);
        }
        self.switch.allows(pin, self.running)
    }
}

pub struct Home {
    folder: PathBuf,
    program: PathBuf,
    deed: Deed,
    lookout: Mutex<Lookout>,
}

impl Home {
    pub fn new(folder: PathBuf, program: PathBuf, deed: Deed) -> Arc<Self> {
        Arc::new(Self {
            folder,
            program,
            deed,
            lookout: Mutex::new(Lookout {
                looked: None,
                whole: None,
                switch: Switch::shut(),
                installed: false,
                running: false,
            }),
        })
    }

    fn look(&self, fresh: Duration) -> MutexGuard<'_, Lookout> {
        let mut seen = self.lookout.lock().unwrap_or_else(|e| e.into_inner());
        if seen.looked.is_some_and(|at| at.elapsed() < fresh) {
            return seen;
        }
        seen.looked = Some(Instant::now());
        seen.installed = self.deed.app.is_file();
        match read(&self.folder.join(SWITCH)) {
            Some(switch) => {
                seen.switch = switch;
                seen.whole = Some(Instant::now());
            }
            None if seen.whole.is_some_and(|at| at.elapsed() < TORN) => {}
            None => seen.switch = Switch::shut(),
        }
        seen.running = seen.switch.app_runs();
        seen
    }
}

impl House for Home {
    fn knows(&self, pin: &str) -> bool {
        self.deed.viewers.iter().any(|v| v.pin == pin)
    }

    fn allows(&self, pin: &str) -> std::result::Result<(), &'static str> {
        let known = self.look(FRESH).answer(pin);
        known.or_else(|_| self.look(Duration::ZERO).answer(pin))
    }

    fn may_block(&self, pin: &str) -> bool {
        self.look(FRESH).switch.may_block.iter().any(|p| p == pin)
    }

    fn desk(&self) -> BoxFuture<'static, Result<Frames>> {
        let program = self.program.clone();
        async move { open_desk(&program).await.map_err(LinkError::from) }.boxed()
    }

    fn ctrl_alt_del(&self) -> BoxFuture<'static, Result<()>> {
        async {
            tokio::task::spawn_blocking(press)
                .await
                .map_err(|e| LinkError::Io(e.to_string()))?
                .map_err(|e| LinkError::Io(e.to_string()))
        }
        .boxed()
    }

    fn open_app(&self) -> BoxFuture<'static, Result<()>> {
        let deed = self.deed.clone();
        async move {
            tokio::task::spawn_blocking(move || open_app(&deed))
                .await
                .map_err(|e| LinkError::Io(e.to_string()))?
                .map_err(|e| LinkError::Io(e.to_string()))
        }
        .boxed()
    }
}

struct Leash {
    pipe: NamedPipeServer,
    _job: OwnedHandle,
}

impl AsyncRead for Leash {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_read(cx, buf)
    }
}

impl AsyncWrite for Leash {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.pipe).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_shutdown(cx)
    }
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: the limits are plain data of the size passed, and the job is owned at once.
    unsafe {
        let job = owned(CreateJobObjectW(std::ptr::null(), std::ptr::null()))?;
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        done(SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        ))?;
        Ok(job)
    }
}

async fn open_desk(program: &Path) -> io::Result<Frames> {
    let session = sessions::console()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no session on the screen"))?;
    let name = format!(
        r"\\.\pipe\omniget-fullcontrol-{}",
        uuid::Uuid::new_v4().simple()
    );
    let pipe = {
        let rule = AccessRule::new("D:P(A;;GA;;;SY)")?;
        let mut attributes = rule.attributes();
        // SAFETY: the attributes and the rule they point to outlive the call.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .max_instances(1)
                .in_buffer_size(256 * 1024)
                .out_buffer_size(64 * 1024)
                .create_with_security_attributes_raw(
                    &name,
                    std::ptr::from_mut(&mut attributes).cast(),
                )?
        }
    };
    let (job, pid) = {
        let job = job()?;
        let token = sessions::system_for(session)?;
        let line = command_line(&[program.display().to_string(), DESK.into(), name]);
        let started = sessions::launch(&token, program, &line, true)?;
        // SAFETY: both handles are open; the program runs only once it is inside the job.
        unsafe {
            done(AssignProcessToJobObject(
                job.as_raw_handle(),
                started.process.as_raw_handle(),
            ))?;
            ResumeThread(started.thread.as_raw_handle());
        }
        (job, started.pid)
    };
    tokio::time::timeout(COMES_IN, pipe.connect())
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    if client_of(&pipe) != Some(pid) {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(trusted(Leash { pipe, _job: job }))
}

fn client_of(pipe: &NamedPipeServer) -> Option<u32> {
    use windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId;
    let mut pid = 0;
    // SAFETY: the pipe is open and the number is written to a live local.
    let known = unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) };
    (known != 0).then_some(pid)
}

struct Policy {
    key: HKEY,
    before: Option<u32>,
}

// WHY: Windows only takes Ctrl+Alt+Del from a service while this policy allows it.
impl Policy {
    fn allow() -> io::Result<Self> {
        let mut key = std::ptr::null_mut();
        // SAFETY: the texts end in a zero and the key is closed on drop.
        let opened = unsafe {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                wide(POLICY).as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_64KEY,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        };
        if opened != 0 {
            return Err(io::Error::from_raw_os_error(opened as i32));
        }
        let (mut value, mut size, mut kind) = (0u32, 4u32, 0);
        // SAFETY: the key is open and the buffer has the size passed.
        let known = unsafe {
            RegQueryValueExW(
                key,
                wide(MAY_PRESS).as_ptr(),
                std::ptr::null(),
                &mut kind,
                std::ptr::from_mut(&mut value).cast(),
                &mut size,
            )
        };
        let policy = Self {
            key,
            before: (known == 0 && kind == REG_DWORD).then_some(value),
        };
        if value & SERVICES_MAY == 0 || policy.before.is_none() {
            policy.set(value | SERVICES_MAY)?;
        }
        Ok(policy)
    }

    fn set(&self, value: u32) -> io::Result<()> {
        // SAFETY: the key is open and the value has four bytes.
        let set = unsafe {
            RegSetValueExW(
                self.key,
                wide(MAY_PRESS).as_ptr(),
                0,
                REG_DWORD,
                std::ptr::from_ref(&value).cast(),
                4,
            )
        };
        if set != 0 {
            return Err(io::Error::from_raw_os_error(set as i32));
        }
        Ok(())
    }
}

impl Drop for Policy {
    fn drop(&mut self) {
        match self.before {
            Some(before) => {
                let _ = self.set(before);
            }
            // SAFETY: the key is open and the text ends in a zero.
            None => unsafe {
                RegDeleteValueW(self.key, wide(MAY_PRESS).as_ptr());
            },
        }
        // SAFETY: the key belongs to this value and is closed once.
        unsafe { RegCloseKey(self.key) };
    }
}

fn press() -> io::Result<()> {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _policy = Policy::allow()?;
    // SAFETY: the library comes from the system folder and SendSAS takes one BOOL and returns
    // nothing; the library is freed after the call.
    unsafe {
        let library = LoadLibraryExW(
            wide("sas.dll").as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if library.is_null() {
            return Err(io::Error::last_os_error());
        }
        let Some(send) = GetProcAddress(library, c"SendSAS".as_ptr().cast()) else {
            let missing = io::Error::last_os_error();
            FreeLibrary(library);
            return Err(missing);
        };
        let send: unsafe extern "system" fn(i32) = std::mem::transmute(send);
        send(0);
        std::thread::sleep(PRESSED);
        FreeLibrary(library);
    }
    Ok(())
}

fn open_app(deed: &Deed) -> io::Result<()> {
    let session = sessions::console().ok_or(io::ErrorKind::NotFound)?;
    let person = sessions::person_in(session)?;
    if sid_of(person.as_handle())? != deed.owner {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let line = command_line(&[deed.app.display().to_string(), AUTOSTART_FLAG.into()]);
    sessions::launch(&person, &deed.app, &line, false).map(|_| ())
}
