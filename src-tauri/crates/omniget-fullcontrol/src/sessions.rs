use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::Path;

use windows_sys::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, SetTokenInformation, TokenPrimary, TokenSessionId,
    TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_QUERY,
};
use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows_sys::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTSFreeMemory, WTSGetActiveConsoleSessionId, WTSQuerySessionInformationW,
    WTSQueryUserToken, WTSUserName, WTS_CURRENT_SERVER_HANDLE,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, GetCurrentProcess, GetCurrentProcessId, OpenProcessToken,
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
};

use crate::win::{done, owned, wide};

const NOBODY: u32 = u32::MAX;

pub fn console() -> Option<u32> {
    // SAFETY: takes nothing and only answers a number.
    let session = unsafe { WTSGetActiveConsoleSessionId() };
    (session != NOBODY).then_some(session)
}

pub fn mine() -> Option<u32> {
    let mut session = 0;
    // SAFETY: the number is written to a live local.
    let known = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    (known != 0).then_some(session)
}

pub fn user_in(session: u32) -> String {
    let (mut text, mut bytes) = (std::ptr::null_mut(), 0);
    // SAFETY: the returned text is read within its size and freed once.
    unsafe {
        let known = WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            session,
            WTSUserName,
            &mut text,
            &mut bytes,
        );
        if known == 0 || text.is_null() {
            return String::new();
        }
        let units = std::slice::from_raw_parts(text, bytes as usize / 2);
        let name = units.iter().copied().take_while(|c| *c != 0);
        let name = char::decode_utf16(name)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        WTSFreeMemory(text.cast());
        name
    }
}

pub fn system_for(session: u32) -> io::Result<OwnedHandle> {
    let (mut own, mut moved) = (std::ptr::null_mut(), std::ptr::null_mut());
    let rights = TOKEN_ASSIGN_PRIMARY
        | TOKEN_DUPLICATE
        | TOKEN_QUERY
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_SESSIONID;
    // SAFETY: both tokens are owned as soon as they exist and every buffer is a live local.
    unsafe {
        done(OpenProcessToken(GetCurrentProcess(), rights, &mut own))?;
        let own = owned(own)?;
        done(DuplicateTokenEx(
            own.as_raw_handle(),
            rights,
            std::ptr::null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut moved,
        ))?;
        let moved = owned(moved)?;
        done(SetTokenInformation(
            moved.as_raw_handle(),
            TokenSessionId,
            std::ptr::from_ref(&session).cast(),
            std::mem::size_of::<u32>() as u32,
        ))?;
        Ok(moved)
    }
}

pub fn person_in(session: u32) -> io::Result<OwnedHandle> {
    let mut token = std::ptr::null_mut();
    // SAFETY: the token is owned as soon as it exists.
    unsafe {
        done(WTSQueryUserToken(session, &mut token))?;
        owned(token)
    }
}

struct Surroundings(*mut c_void);

impl Drop for Surroundings {
    fn drop(&mut self) {
        // SAFETY: the block came from CreateEnvironmentBlock and is destroyed once.
        unsafe { DestroyEnvironmentBlock(self.0) };
    }
}

pub struct Started {
    pub process: OwnedHandle,
    pub thread: OwnedHandle,
    pub pid: u32,
}

pub fn launch(token: &OwnedHandle, program: &Path, line: &str, own: bool) -> io::Result<Started> {
    let mut line = wide(line);
    let mut desktop = wide("winsta0\\default");
    let folder = program.parent().map(wide);
    let mut block = std::ptr::null_mut();
    // SAFETY: every text ends in a zero and outlives the call; the handles are owned at once.
    unsafe {
        let surroundings = if own {
            None
        } else {
            done(CreateEnvironmentBlock(&mut block, token.as_raw_handle(), 0))?;
            Some(Surroundings(block))
        };
        let mut start: STARTUPINFOW = std::mem::zeroed();
        start.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        start.lpDesktop = desktop.as_mut_ptr();
        let mut made: PROCESS_INFORMATION = std::mem::zeroed();
        done(CreateProcessAsUserW(
            token.as_raw_handle(),
            wide(program).as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_UNICODE_ENVIRONMENT | if own { CREATE_SUSPENDED } else { 0 },
            surroundings
                .as_ref()
                .map_or(std::ptr::null(), |s| s.0.cast_const()),
            folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()),
            &start,
            &mut made,
        ))?;
        Ok(Started {
            process: owned(made.hProcess)?,
            thread: owned(made.hThread)?,
            pid: made.dwProcessId,
        })
    }
}
