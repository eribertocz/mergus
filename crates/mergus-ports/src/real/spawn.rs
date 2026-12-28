//! Child processes of the operating system that run beside this one.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{
    CancelToken, Child, Operation, Place, PortError, PortName, ProcessCommand, Said, Spawner,
    message,
};

/// Starts child processes of the operating system.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealSpawner;

/// Gives the port error of an I/O error of `operation` on `target`.
fn at(operation: Operation, target: impl Into<Said>) -> impl Fn(std::io::Error) -> PortError {
    let target = target.into();
    move |error| Place::new(PortName::Process, operation, target.clone()).io(&error)
}

/// A child process of the operating system.
struct RealChild {
    child: std::process::Child,
}

impl Spawner for RealSpawner {
    fn spawn(&self, command: &ProcessCommand) -> Result<Box<dyn Child>, PortError> {
        start(command, (Stdio::piped(), Stdio::inherit()), Tie::Terminal)
    }

    fn detach(
        &self,
        command: &ProcessCommand,
        output: Option<&Path>,
    ) -> Result<Box<dyn Child>, PortError> {
        let Some(path) = output else {
            return start(command, (Stdio::null(), Stdio::null()), Tie::None);
        };
        let shown = path.display().to_string();
        let failed = at(Operation::Create, &shown);
        // Both ends append, so that a line of one never writes over a line of the other.
        let mut new = std::fs::OpenOptions::new();
        let file = new.append(true).create_new(true).open(path);
        let file = file.map_err(&failed)?;
        let errors = file.try_clone().map_err(&failed)?;
        start(command, (file.into(), errors.into()), Tie::None)
    }

    fn own_id(&self) -> u32 {
        std::process::id()
    }

    fn current_exe(&self) -> Result<PathBuf, PortError> {
        std::env::current_exe().map_err(at(Operation::Find, message!("ports-this-executable")))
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
            .map_err(at(Operation::WaitFor, message!("ports-a-child-process")))
    }

    fn interrupt(&mut self) -> Result<(), PortError> {
        interrupt_group(&mut self.child)
    }

    fn kill(&mut self) -> Result<(), PortError> {
        self.child
            .kill()
            .map_err(at(Operation::Stop, message!("ports-a-child-process")))
    }
}

/// What a child keeps of the terminal of this process.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tie {
    /// It ends with the terminal, but not with its Ctrl-C.
    Terminal,
    /// Nothing: it goes on after this process and its terminal.
    None,
}

/// Starts `command` in a process group of its own, with nothing to read.
fn start(
    command: &ProcessCommand,
    (stdout, stderr): (Stdio, Stdio),
    tie: Tie,
) -> Result<Box<dyn Child>, PortError> {
    let mut child = Command::new(&command.program);
    child
        .args(&command.args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    if command.clear_env {
        child.env_clear();
    }
    child.envs(command.env.iter().map(|(name, value)| (name, value)));
    if let Some(dir) = &command.current_dir {
        child.current_dir(dir);
    }
    own_group(&mut child, tie);
    let child = child
        .spawn()
        .map_err(at(Operation::Start, &command.program))?;
    Ok(Box::new(RealChild { child }))
}

/// Puts the child in a process group of its own, so that the Ctrl-C of a terminal reaches
/// this process only. The end of a terminal reaches only the group in its foreground, which is
/// never this one. A console of Windows that closes ends every process it has: there, a child
/// with no tie gets a console of its own, without a window.
fn own_group(command: &mut Command, tie: Tie) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = tie;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(match tie {
            // `CREATE_NEW_PROCESS_GROUP` of the Windows API.
            Tie::Terminal => 0x0000_0200,
            // The same, with `CREATE_NO_WINDOW`.
            Tie::None => 0x0800_0200,
        });
    }
}

/// Sends SIGINT to the process group of the child, which is its own.
#[cfg(unix)]
fn interrupt_group(child: &mut std::process::Child) -> Result<(), PortError> {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    let place = || {
        Place::new(
            PortName::Process,
            Operation::Interrupt,
            message!("ports-a-child-process"),
        )
    };
    let group = i32::try_from(child.id())
        .map_err(|_| place().failed(message!("ports-why-process-id", pid = child.id())))?;
    killpg(Pid::from_raw(group), Signal::SIGINT).map_err(|error| place().io(&error.into()))
}

/// Windows sends the Ctrl-Break event only through `GenerateConsoleCtrlEvent`, which has no
/// safe binding, and this crate has no `unsafe` (MG-REQ-0009): the child is ended instead.
#[cfg(windows)]
fn interrupt_group(child: &mut std::process::Child) -> Result<(), PortError> {
    child
        .kill()
        .map_err(at(Operation::Stop, message!("ports-a-child-process")))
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
    fn mg_req_1430_4_a_detached_child_writes_to_its_file_and_not_here() {
        let name = format!("mergus-detached-{}", std::process::id());
        let output = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&output);
        let command = shell("echo one; echo two >&2; exit 3");
        let mut child = RealSpawner.detach(&command, Some(&output)).unwrap();
        assert!(child.take_stdout().is_none());
        assert_eq!(wait(child.as_mut()), Some(3));
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "one\ntwo\n");
        // A file that is there is never written over.
        assert!(RealSpawner.detach(&command, Some(&output)).is_err());
        std::fs::remove_file(&output).unwrap();
        let mut child = RealSpawner.detach(&command, None).unwrap();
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
