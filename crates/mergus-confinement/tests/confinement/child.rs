//! A confined child that runs one probe, and the directories around it.

use std::fmt::Debug;
use std::io::{ErrorKind, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use mergus_confinement::{Command, ConfinedChild, ConfinementError, ReadPath, spawn};

/// The mark before what a probe saw, among what the test harness prints.
pub(crate) const MARK: &str = "outcome: ";

/// The directories of one test.
pub(crate) struct Setting {
    /// The program of the child, in `given`.
    pub(crate) program: PathBuf,
    /// The working directory of the child.
    pub(crate) dir: PathBuf,
    /// A directory the child may read, with `data.txt`.
    pub(crate) given: PathBuf,
    /// A directory the child knows nothing of, with `secret.txt`.
    pub(crate) outside: PathBuf,
}

impl Setting {
    /// The command that runs the probe `name` on `target`.
    pub(crate) fn command(&self, name: &str, target: &str) -> Command {
        let mut env = vec![("MERGUS_PROBE".to_owned(), format!("{name}|{target}"))];
        if let Ok(root) = std::env::var("SYSTEMROOT") {
            env.push(("SYSTEMROOT".to_owned(), root));
        }
        for name in ["TEMP", "TMP"] {
            env.push((name.to_owned(), self.dir.display().to_string()));
        }
        Command {
            program: self.program.clone(),
            args: ["--exact", "probe::probe", "--nocapture", "--test-threads=1"]
                .map(str::to_owned)
                .to_vec(),
            env,
            dir: self.dir.clone(),
            read: vec![ReadPath {
                path: self.given.clone(),
                owned: true,
            }],
        }
    }
}

impl Drop for Setting {
    fn drop(&mut self) {
        if let Some(root) = self.dir.parent() {
            let removed = std::fs::remove_dir_all(root);
            assert!(removed.is_ok() || std::thread::panicking(), "{removed:?}");
        }
    }
}

/// New directories for the test `name`.
#[cfg(test)]
pub(crate) fn setting(name: &str) -> Setting {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-confinement-{name}-{}-{next}",
        std::process::id()
    ));
    let [dir, given, outside] = ["dir", "given", "outside"].map(|part| root.join(part));
    for path in [&dir, &given, &outside] {
        std::fs::create_dir_all(path).unwrap();
    }
    let program = given.join(if cfg!(windows) { "probe.exe" } else { "probe" });
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    std::fs::write(given.join("data.txt"), "data").unwrap();
    std::fs::write(outside.join("secret.txt"), "secret").unwrap();
    Setting {
        program,
        dir,
        given,
        outside,
    }
}

/// Starts the probe `name` on `target`, confined.
#[cfg(test)]
pub(crate) fn start(setting: &Setting, name: &str, target: &str) -> ConfinedChild {
    started(&setting.command(name, target))
}

/// Starts `command`, confined.
#[cfg(test)]
fn started(command: &Command) -> ConfinedChild {
    once_free(
        || spawn(command),
        |error| match error {
            ConfinementError::Start { error, .. } => Some(error.kind()),
            _ => None,
        },
    )
}

/// What `start` returns, tried again while the program is "busy", which `kind` tells from its
/// error: a test running in parallel may fork while another one still writes its copy, and the
/// forked child keeps that descriptor until it runs its own program.
#[cfg(test)]
pub(crate) fn once_free<T, E: Debug>(
    mut start: impl FnMut() -> Result<T, E>,
    kind: impl Fn(&E) -> Option<ErrorKind>,
) -> T {
    for _ in 0..100 {
        match start() {
            Err(error) if kind(&error) == Some(ErrorKind::ExecutableFileBusy) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return result.unwrap(),
        }
    }
    start().unwrap()
}

/// What the probe `name` saw on `target`: `ok`, the kind of the error, or what it printed.
#[cfg(test)]
pub(crate) fn outcome(setting: &Setting, name: &str, target: &str) -> String {
    seen_by(&setting.command(name, target))
}

/// What the probe of `command` saw.
#[cfg(test)]
pub(crate) fn seen_by(command: &Command) -> String {
    let mut child = started(command);
    let mut pipes = child.take_pipes().unwrap();
    drop(pipes.stdin);
    let mut stdout = String::new();
    pipes.stdout.read_to_string(&mut stdout).unwrap();
    let mut stderr = String::new();
    pipes.stderr.read_to_string(&mut stderr).unwrap();
    let code = loop {
        if let Some(code) = child.try_wait().unwrap() {
            break code;
        }
        std::thread::yield_now();
    };
    stdout
        .lines()
        .find_map(|line| line.split_once(MARK))
        .map(|(_, seen)| seen.to_owned())
        .unwrap_or_else(|| panic!("{:?}: {code:?}\n{stdout}\n{stderr}", command.env))
}
