//! The AppContainer of one child: a name and its security identifier. Windows keeps a folder
//! and some registry keys for it, removed when the child ends (MG-REQ-0688.8).

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, STILL_ACTIVE};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
};
use windows_sys::Win32::Security::{FreeSid, PSID};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use super::{missing, wide};
use crate::{ConfinementError, Reason};

/// The start of the name of every AppContainer of Mergus; the process that created it and a
/// number follow.
const PREFIX: &str = "mergus.child.";

/// An AppContainer, deleted when dropped.
#[derive(Debug)]
pub(super) struct Container {
    name: String,
    sid: PSID,
}

// SAFETY: `sid` points to memory that only this value frees, and nothing writes it, so any
// thread may read or free it.
unsafe impl Send for Container {}

impl Container {
    /// Creates one with a new name and no capability.
    pub(super) fn create() -> Result<Self, ConfinementError> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{PREFIX}{}.{next}", std::process::id());
        // An earlier process of the same number may have left one.
        delete(&name);
        let text = wide(&name);
        let mut sid: PSID = std::ptr::null_mut();
        // SAFETY: `text` ends with a zero and outlives the call, there is no capability, and
        // `sid` receives a pointer that `Drop` frees.
        let done = unsafe {
            CreateAppContainerProfile(
                text.as_ptr(),
                text.as_ptr(),
                text.as_ptr(),
                std::ptr::null(),
                0,
                &raw mut sid,
            )
        };
        if done < 0 || sid.is_null() {
            return Err(missing(Reason::of(&io::Error::from_raw_os_error(done))));
        }
        Ok(Self { name, sid })
    }

    /// Its security identifier, valid as long as `self`.
    pub(super) fn sid(&self) -> PSID {
        self.sid
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        delete(&self.name);
        // SAFETY: `CreateAppContainerProfile` gave `sid`, to be freed with this call, once.
        unsafe { FreeSid(self.sid) };
    }
}

/// Deletes the AppContainer `name`; one that does not exist is not an error.
fn delete(name: &str) {
    let text = wide(name);
    // SAFETY: `text` ends with a zero and outlives the call.
    let _ignored = unsafe { DeleteAppContainerProfile(text.as_ptr()) };
}

/// Deletes the AppContainers of processes of Mergus that ended without deleting them. Windows
/// keeps the folder of each under its name.
pub(super) fn remove_abandoned() {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(PathBuf::from(local).join("Packages")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let owner = name
            .strip_prefix(PREFIX)
            .and_then(|rest| rest.split_once('.'))
            .and_then(|(owner, _)| owner.parse().ok());
        if owner.is_some_and(|owner| !runs(owner)) {
            delete(name);
        }
    }
}

/// Whether the process `id` runs. One this user may not ask about does.
fn runs(id: u32) -> bool {
    /// What Windows answers when no process has the number.
    const NO_SUCH_PROCESS: i32 = 87;
    // SAFETY: the call takes numbers and returns a handle, closed below, or null.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    if handle.is_null() {
        return io::Error::last_os_error().raw_os_error() != Some(NO_SUCH_PROCESS);
    }
    let mut code = 0;
    // SAFETY: `handle` is open and `code` receives a number.
    let known = unsafe { GetExitCodeProcess(handle, &raw mut code) } != 0;
    // SAFETY: `handle` is open, and not used after this.
    unsafe { CloseHandle(handle) };
    !known || code == STILL_ACTIVE.cast_unsigned()
}

/// `sid` as text, such as `S-1-15-2-1`.
pub(super) fn text(sid: PSID) -> io::Result<String> {
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sid` is a valid identifier, and `text` receives a string freed below.
    if unsafe { ConvertSidToStringSidW(sid, &raw mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut units = Vec::new();
    let mut place = text;
    loop {
        // SAFETY: the string ends with a zero, where the loop stops, so `place` is inside it.
        let unit = unsafe { *place };
        if unit == 0 {
            break;
        }
        units.push(unit);
        // SAFETY: the unit read is not the last, so the next one is inside the string.
        place = unsafe { place.add(1) };
    }
    // SAFETY: `ConvertSidToStringSidW` gave `text`, to be freed with this call, once.
    unsafe { LocalFree(text.cast()) };
    Ok(String::from_utf16_lossy(&units))
}
