//! Child processes of the operating system that run beside this one.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::{CancelToken, Child, Place, PortError, PortName, ProcessCommand, Spawner};

/// Starts child processes of the operating system.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealSpawner;

/// Gives the port error of an I/O error of `operation` on `target`.
fn at(operation: &'static str, target: &str) -> impl Fn(std::io::Error) -> PortError {
    move |error| Place::new(PortName::Process, operation, target).io(&error)
}

/// A child process of the operating system.
struct RealChild {
    child: std::process::Child,
}

impl Spawner for RealSpawner {
    fn spawn(&self, command: &ProcessCommand) -> Result<Box<dyn Child>, PortError> {
        let mut child = Command::new(&command.program);
        child
            .args(&command.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if command.clear_env {
            child.env_clear();
        }
        child.envs(command.env.iter().map(|(name, value)| (name, value)));
        if let Some(dir) = &command.current_dir {
            child.current_dir(dir);
        }
        own_group(&mut child);
        let child = child.spawn().map_err(at("start", &command.program))?;
        Ok(Box::new(RealChild { child }))
    }

    fn own_id(&self) -> u32 {
        std::process::id()
    }

    fn current_exe(&self) -> Result<PathBuf, PortError> {
        std::env::current_exe().map_err(at("find", "the executable of this process"))
    }

    fn on_termination(&self, token: CancelToken) {
        watch_termination(&token);
    }
}

impl Child for RealChild {
    fn id(&self) -> u32 {
        self.child.id()
    }

    fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
        self.child
            .stdout
            .take()
            .map(|stdout| Box::new(stdout) as Box<dyn Read + Send>)
    }

    fn try_wait(&mut self) -> Result<Option<Option<i32>>, PortError> {
        self.child
            .try_wait()
            .map(|status| status.map(|status| status.code()))
            .map_err(at("wait for", "a child process"))
    }

    fn interrupt(&mut self) -> Result<(), PortError> {
        interrupt_group(&mut self.child)
    }

    fn kill(&mut self) -> Result<(), PortError> {
        self.child.kill().map_err(at("stop", "a child process"))
    }
}

/// Puts the child in a process group of its own, so that the Ctrl-C of a terminal reaches
/// this process only.
#[cfg(unix)]
fn own_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

/// Starts the child in a new console process group, so that the Ctrl-C of a console reaches
/// this process only.
#[cfg(windows)]
fn own_group(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    /// `CREATE_NEW_PROCESS_GROUP` of the Windows API.
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
}

/// Sends SIGINT to the process group of the child, which is its own.
#[cfg(unix)]
fn interrupt_group(child: &mut std::process::Child) -> Result<(), PortError> {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    let place = || Place::new(PortName::Process, "interrupt", "a child process");
    let group = i32::try_from(child.id())
        .map_err(|_| place().failed(format!("process id {}", child.id())))?;
    killpg(Pid::from_raw(group), Signal::SIGINT).map_err(|error| place().io(&error.into()))
}

/// Windows sends the Ctrl-Break event only through `GenerateConsoleCtrlEvent`, which has no
/// safe binding, and this crate has no `unsafe` (MG-REQ-0009): the child is ended instead.
#[cfg(windows)]
fn interrupt_group(child: &mut std::process::Child) -> Result<(), PortError> {
    child.kill().map_err(at("stop", "a child process"))
}

/// Cancels `token` on SIGTERM.
#[cfg(unix)]
fn watch_termination(token: &CancelToken) {
    // A handler that cannot be registered leaves SIGTERM its default, which ends the process.
    let _ = signal_hook::flag::register(signal_hook::consts::SIGTERM, token.flag());
}

/// The console's close event has no safe binding on Windows, and this crate has no `unsafe`
/// (MG-REQ-0009): it keeps its default, which ends the process.
#[cfg(windows)]
fn watch_termination(_token: &CancelToken) {}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Read;
    use std::time::{Duration, Instant};

    use super::RealSpawner;
    use crate::{ProcessCommand, Spawner};

    fn shell(script: &str) -> ProcessCommand {
        ProcessCommand {
            program: "sh".to_owned(),
            args: vec!["-c".to_owned(), script.to_owned()],
            ..ProcessCommand::default()
        }
    }

    /// Waits for the child to end, at most 20 seconds, and returns its exit code.
    #[cfg(test)]
    fn wait(child: &mut dyn crate::Child) -> Option<i32> {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if let Some(code) = child.try_wait().unwrap() {
                return code;
            }
            std::thread::yield_now();
        }
        panic!("the child did not end");
    }

    #[test]
    fn real_spawner_streams_the_output_and_the_exit_code() {
        let mut child = RealSpawner
            .spawn(&shell("echo one; echo two; exit 3"))
            .unwrap();
        let mut text = String::new();
        child
            .take_stdout()
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "one\ntwo\n");
        assert!(child.take_stdout().is_none());
        assert_eq!(wait(child.as_mut()), Some(3));
    }

    #[test]
    fn real_spawner_interrupts_the_group_of_the_child() {
        // Without a signal it ends by itself after 60 seconds or more, far longer than any
        // pause of this process between its lines, and says so.
        let script = "trap 'echo stopped; exit 7' INT; echo ready; \
                      for i in $(seq 1200); do sleep 0.05; done; echo no signal came; exit 8";
        let mut child = RealSpawner.spawn(&shell(script)).unwrap();
        let mut stdout = child.take_stdout().unwrap();
        let mut ready = [0_u8; 6];
        stdout.read_exact(&mut ready).unwrap();
        child.interrupt().unwrap();
        let mut rest = String::new();
        stdout.read_to_string(&mut rest).unwrap();
        let code = wait(child.as_mut());
        assert_eq!((rest.as_str(), code), ("stopped\n", Some(7)));
    }

    #[test]
    fn real_spawner_stops_a_child() {
        let mut child = RealSpawner.spawn(&shell("exec sleep 5")).unwrap();
        child.kill().unwrap();
        assert_eq!(wait(child.as_mut()), None);
    }

    #[test]
    fn real_spawner_knows_its_own_process() {
        assert!(RealSpawner.own_id() > 0);
        assert!(RealSpawner.current_exe().unwrap().is_absolute());
    }
}
