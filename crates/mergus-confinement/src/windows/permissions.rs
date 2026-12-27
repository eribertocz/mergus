//! What the AppContainer of a child may open. Windows refuses it every file whose permissions
//! do not name it, or every AppContainer. They change only on directories Mergus created
//! (MG-REQ-0688.7), with `icacls`, a program of Windows.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Stdio};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid,
    GetAce, INHERIT_ONLY_ACE, PSID, SECURITY_MAX_SID_SIZE, WinBuiltinAnyPackageSid,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};

use super::{container, missing, wide};
use crate::{ConfinementError, ReadPath, Reason};

/// The identifier of every AppContainer, as `icacls` takes it.
const EVERY_CONTAINER: &str = "*S-1-15-2-1";

/// The right to read and run a directory and everything under it.
const READ: &str = "(OI)(CI)RX";

/// The right to change a directory and everything under it.
const WRITE: &str = "(OI)(CI)M";

/// Lets every AppContainer read `read`, or fails with the command that would when Mergus did
/// not create it.
pub(super) fn let_read(read: &ReadPath) -> Result<(), ConfinementError> {
    let failed = |error: io::Error| refused(&read.path, &error);
    if is_readable(&read.path).map_err(failed)? {
        return Ok(());
    }
    if !read.owned {
        return Err(ConfinementError::Unreadable {
            path: read.path.clone(),
            command: format!(
                "icacls \"{}\" /grant \"{EVERY_CONTAINER}:{READ}\"",
                read.path.display()
            ),
        });
    }
    grant(&read.path, &format!("{EVERY_CONTAINER}:{READ}")).map_err(failed)
}

/// Lets the AppContainer `sid` change the directory `dir`.
pub(super) fn let_write(dir: &Path, sid: PSID) -> Result<(), ConfinementError> {
    container::text(sid)
        .and_then(|sid| grant(dir, &format!("*{sid}:{WRITE}")))
        .map_err(|error| refused(dir, &error))
}

/// Adds `permission` to those of `path`; what is under it inherits them.
fn grant(path: &Path, permission: &str) -> io::Result<()> {
    let system = std::env::var_os("SYSTEMROOT").unwrap_or_else(|| "C:\\Windows".into());
    let output = StdCommand::new(PathBuf::from(system).join("System32").join("icacls.exe"))
        .arg(path)
        .args(["/grant", permission, "/Q"])
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let mut said = output.stdout;
    said.extend(output.stderr);
    let said = String::from_utf8_lossy(&said);
    Err(Reason::new("confinement-icacls", said.trim()).into())
}

/// The error of the permissions of `path`, which did not change because of `error`.
fn refused(path: &Path, error: &io::Error) -> ConfinementError {
    let mut reason = Reason::of(error);
    if reason.key == "confinement-said" {
        reason.key = "confinement-said-of";
    }
    reason.variables.push(("path", path.display().to_string()));
    missing(reason)
}

/// Whether the permissions of `path` let every AppContainer read and run it.
fn is_readable(path: &Path) -> io::Result<bool> {
    let name = wide(path);
    let mut list: *mut ACL = std::ptr::null_mut();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: `name` ends with a zero; `list` receives a pointer into `descriptor`, which is
    // freed below, after the last use of `list`.
    let done = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut list,
            std::ptr::null_mut(),
            &raw mut descriptor,
        )
    };
    if done != 0 {
        return Err(io::Error::from_raw_os_error(done.cast_signed()));
    }
    let answer = every_container().map(|sid| !list.is_null() && allows(list, &sid));
    // SAFETY: `GetNamedSecurityInfoW` gave `descriptor`, to be freed with this call, once.
    unsafe { LocalFree(descriptor) };
    answer
}

/// The room of a security identifier, aligned as Windows wants it.
type Sid = [u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];

/// The identifier of every AppContainer.
fn every_container() -> io::Result<Sid> {
    let mut sid: Sid = [0; _];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: `sid` has room for the `size` bytes of the longest identifier.
    let done = unsafe {
        CreateWellKnownSid(
            WinBuiltinAnyPackageSid,
            std::ptr::null_mut(),
            sid.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(sid)
}

/// Whether an entry of `list` gives `sid` the right to read and run.
fn allows(list: *const ACL, sid: &Sid) -> bool {
    /// The type of an entry that allows.
    const ALLOWED: u8 = 0;
    const NEEDED: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
    // SAFETY: the caller gives a list that is not null and stays valid during the call.
    let count = unsafe { (*list).AceCount };
    (0..u32::from(count)).any(|index| {
        let mut entry = std::ptr::null_mut();
        // SAFETY: `index` is below the count of `list`; `entry` receives a pointer into it.
        if unsafe { GetAce(list, index, &raw mut entry) } == 0 {
            return false;
        }
        // SAFETY: every entry starts with its header.
        let header = unsafe { *entry.cast::<ACE_HEADER>() };
        if header.AceType != ALLOWED || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0 {
            return false;
        }
        let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
        // SAFETY: the type of the entry says it has this layout, with the identifier from
        // `SidStart` on, and `sid` is a valid identifier.
        unsafe {
            (*entry).Mask & NEEDED == NEEDED
                && EqualSid(
                    (&raw const (*entry).SidStart).cast_mut().cast(),
                    sid.as_ptr().cast_mut().cast(),
                ) != 0
        }
    })
}
