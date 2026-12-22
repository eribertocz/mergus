//! The process of the child, which the standard library cannot start in an AppContainer.

use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::{SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, STARTUPINFOW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::container::Container;
use super::wide;
use crate::Command;
use crate::child::{ConfinedChild, Pipes, Process};

/// `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED`: the process starts no other.
const NO_CHILD_PROCESS: u32 = 1;

/// A process and the AppContainer it runs in, deleted after it.
#[derive(Debug)]
struct Contained {
    process: OwnedHandle,
    _container: Container,
}

impl Contained {
    fn handle(&self) -> HANDLE {
        self.process.as_raw_handle()
    }
}

impl Process for Contained {
    fn try_wait(&mut self) -> io::Result<Option<Option<i32>>> {
        // SAFETY: the handle is open as long as `self`.
        match unsafe { WaitForSingleObject(self.handle(), 0) } {
            WAIT_TIMEOUT => Ok(None),
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: the handle is open, and `code` receives a number.
                if unsafe { GetExitCodeProcess(self.handle(), &raw mut code) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(Some(Some(code.cast_signed())))
            }
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn kill(&mut self) -> io::Result<()> {
        // SAFETY: the handle is open as long as `self`.
        if unsafe { TerminateProcess(self.handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn wait(&mut self) -> io::Result<()> {
        // SAFETY: the handle is open as long as `self`.
        if unsafe { WaitForSingleObject(self.handle(), INFINITE) } == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

/// Starts `command` in `container`.
pub(super) fn start(command: &Command, container: Container) -> io::Result<ConfinedChild> {
    let (child_stdin, stdin) = pipe(End::Read)?;
    let (stdout, child_stdout) = pipe(End::Write)?;
    let (stderr, child_stderr) = pipe(End::Write)?;
    let shared = [&child_stdin, &child_stdout, &child_stderr].map(AsRawHandle::as_raw_handle);
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: container.sid(),
        Capabilities: std::ptr::null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let mut attributes = Attributes::new(3)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &capabilities)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &shared)?;
    attributes.set(
        PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
        &NO_CHILD_PROCESS,
    )?;
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of_u32::<STARTUPINFOEXW>(),
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: shared[0],
            hStdOutput: shared[1],
            hStdError: shared[2],
            ..STARTUPINFOW::default()
        },
        lpAttributeList: attributes.pointer(),
    };
    let process = create(command, &startup)?;
    // The process has its own copies of the three ends given to it; these close here, so that a
    // pipe ends when the child does.
    drop((child_stdin, child_stdout, child_stderr));
    let pipes = Pipes {
        stdin: File::from(stdin),
        stdout: File::from(stdout),
        stderr: File::from(stderr),
    };
    let contained = Contained {
        process,
        _container: container,
    };
    Ok(ConfinedChild::new(Box::new(contained), pipes))
}

/// Calls `CreateProcessW` for `command` with `startup`.
fn create(command: &Command, startup: &STARTUPINFOEXW) -> io::Result<OwnedHandle> {
    let program = wide(&command.program);
    let mut line = wide(command_line(command)?);
    let environment = environment(command)?;
    let dir = wide(&command.dir);
    let mut created = PROCESS_INFORMATION::default();
    // SAFETY: every text ends with a zero, the environment with two; they, `startup` and what
    // its attributes name outlive the call; `created` receives two handles, owned below. A
    // process without a console needs no other process for it.
    let done = unsafe {
        CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS,
            environment.as_ptr().cast(),
            dir.as_ptr(),
            (&raw const startup.StartupInfo).cast(),
            &raw mut created,
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so both handles are open and owned by nothing else.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(created.hProcess),
            OwnedHandle::from_raw_handle(created.hThread),
        )
    };
    drop(thread);
    Ok(process)
}

/// The end of a pipe the child gets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Read,
    Write,
}

/// A new pipe, its end to read and its end to write; only `inherited` goes to the child.
fn pipe(inherited: End) -> io::Result<(OwnedHandle, OwnedHandle)> {
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of_u32::<SECURITY_ATTRIBUTES>(),
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 0,
    };
    let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: `security` outlives the call, and `read` and `write` receive two handles.
    if unsafe { CreatePipe(&raw mut read, &raw mut write, &raw const security, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so both handles are open and owned by nothing else.
    let ends = unsafe {
        (
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        )
    };
    let given = if inherited == End::Read { read } else { write };
    // SAFETY: `given` is one of the two open handles.
    if unsafe { SetHandleInformation(given, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(ends)
}

/// The attributes of a new process. Each value set is borrowed, not copied, by Windows.
struct Attributes<'a> {
    /// The list, in words so that it is aligned.
    list: Vec<usize>,
    values: std::marker::PhantomData<&'a ()>,
}

impl<'a> Attributes<'a> {
    /// A list with room for `count` attributes.
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: with no list, the call only gives the size of one.
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &raw mut size);
        }
        let mut list = vec![0_usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: `list` has the `size` bytes the call asked for.
        let done = unsafe {
            InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), count, 0, &raw mut size)
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            list,
            values: std::marker::PhantomData,
        })
    }

    /// Sets `attribute` to `value`, which stays borrowed as long as the list.
    fn set<T>(&mut self, attribute: u32, value: &'a T) -> io::Result<()> {
        // SAFETY: the list was initialized by `new`, and `value` lives as long as it, with its
        // size given.
        let done = unsafe {
            UpdateProcThreadAttribute(
                self.pointer(),
                0,
                attribute as usize,
                std::ptr::from_ref(value).cast(),
                size_of::<T>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// The list, as Windows takes it.
    fn pointer(&mut self) -> *mut std::ffi::c_void {
        self.list.as_mut_ptr().cast()
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: `new` initialized the list, and nothing uses it after this.
        unsafe { DeleteProcThreadAttributeList(self.pointer()) };
    }
}

/// The size of `T`, as Windows takes it.
fn size_of_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

/// The program and the arguments of `command` in one line, quoted so that the C library of the
/// child splits it into the same arguments.
fn command_line(command: &Command) -> io::Result<String> {
    let program = command
        .program
        .to_str()
        .ok_or_else(|| io::Error::other("its path is not Unicode"))?;
    let mut line = format!("\"{program}\"");
    for argument in &command.args {
        if argument.contains('\0') {
            return Err(io::Error::other("an argument holds a zero"));
        }
        line.push_str(" \"");
        let mut backslashes = 0;
        for character in argument.chars() {
            if character == '\\' {
                backslashes += 1;
                continue;
            }
            // Backslashes are doubled only before a quote, which takes one more.
            let doubled = if character == '"' {
                backslashes * 2 + 1
            } else {
                backslashes
            };
            line.extend(std::iter::repeat_n('\\', doubled));
            line.push(character);
            backslashes = 0;
        }
        line.extend(std::iter::repeat_n('\\', backslashes * 2));
        line.push('"');
    }
    Ok(line)
}

/// The variable Windows points at the folder of the AppContainer when it starts the process. It
/// replaces a value, and fails when there is none.
const LOCAL: &str = "LOCALAPPDATA";

/// The environment of `command`: `NAME=value` texts, sorted by name, then an empty one. It has
/// [`LOCAL`], with the directory of the child until Windows replaces it.
fn environment(command: &Command) -> io::Result<Vec<u16>> {
    let mut variables = command.env.clone();
    if !variables
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(LOCAL))
    {
        variables.push((LOCAL.to_owned(), command.dir.display().to_string()));
    }
    variables.sort_by_key(|(name, _)| name.to_uppercase());
    let mut block = Vec::new();
    for (name, value) in &variables {
        if name.contains(['\0', '=']) || value.contains('\0') {
            return Err(io::Error::other(format!(
                "the variable `{name}` is not valid"
            )));
        }
        block.extend(wide(format!("{name}={value}")));
    }
    block.push(0);
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::{command_line, environment};
    use crate::Command;

    #[test]
    fn mg_req_0688_arguments_are_quoted() {
        let command = Command {
            program: "C:\\a b\\p.exe".into(),
            args: ["x y", "say \"hi\"", "end\\", "a\\\"b", ""]
                .map(str::to_owned)
                .to_vec(),
            ..Command::default()
        };
        assert_eq!(
            command_line(&command).unwrap(),
            r#""C:\a b\p.exe" "x y" "say \"hi\"" "end\\" "a\\\"b" """#
        );
    }

    #[test]
    fn mg_req_0688_the_environment_is_sorted_and_ends() {
        let command = Command {
            env: vec![("m".into(), "2".into()), ("A".into(), "1".into())],
            dir: "C:\\d".into(),
            ..Command::default()
        };
        let text = String::from_utf16(&environment(&command).unwrap()).unwrap();
        assert_eq!(text, "A=1\0LOCALAPPDATA=C:\\d\0m=2\0\0");
        let own = Command {
            env: vec![("LocalAppData".into(), "x".into())],
            ..Command::default()
        };
        let text = String::from_utf16(&environment(&own).unwrap()).unwrap();
        assert_eq!(text, "LocalAppData=x\0\0");
    }
}
