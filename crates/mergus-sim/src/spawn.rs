//! Simulated children that run beside the caller: each spawn takes the next child the test
//! queued, which writes its lines and ends with its code, or runs until it is released or
//! interrupted.

use std::collections::VecDeque;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mergus_ports::{
    CancelToken, Child, Operation, Place, PortError, PortName, ProcessCommand, Spawner,
};

use crate::rng::lock;

/// What one simulated child does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimChildScript {
    /// What it writes to standard output, all at once when it starts.
    pub stdout: String,
    /// Its exit code when it ends by itself or is released.
    pub code: Option<i32>,
    /// Whether it runs until [`SimSpawner::release`] or an interrupt ends it.
    pub hold: bool,
    /// Its exit code when it is interrupted.
    pub interrupted_code: Option<i32>,
}

/// The state of one started child, shared by the spawner and the child.
#[derive(Debug, Default)]
struct Started {
    ended: Option<Option<i32>>,
    interrupts: usize,
    killed: bool,
}

/// Simulated children, started in the order the test queued them.
#[derive(Debug)]
pub struct SimSpawner {
    queue: Mutex<VecDeque<SimChildScript>>,
    spawned: Mutex<Vec<ProcessCommand>>,
    started: Mutex<Vec<Arc<Mutex<Started>>>>,
    terminations: Mutex<Vec<CancelToken>>,
    own_id: u32,
    exe: PathBuf,
}

impl Default for SimSpawner {
    fn default() -> Self {
        Self::new(4242, PathBuf::from("/usr/bin/mergus"))
    }
}

impl SimSpawner {
    /// Returns a spawner whose own process id is `own_id` and executable `exe`, with no
    /// child queued.
    #[must_use]
    pub fn new(own_id: u32, exe: PathBuf) -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            spawned: Mutex::new(Vec::new()),
            started: Mutex::new(Vec::new()),
            terminations: Mutex::new(Vec::new()),
            own_id,
            exe,
        }
    }

    /// Queues the child that the next spawn starts.
    pub fn push(&self, script: SimChildScript) {
        lock(&self.queue).push_back(script);
    }

    /// Returns every command started so far, in order.
    #[must_use]
    pub fn spawned(&self) -> Vec<ProcessCommand> {
        lock(&self.spawned).clone()
    }

    /// Ends the held child started `index`-th, from 0, with its `code`.
    pub fn release(&self, index: usize, code: Option<i32>) {
        if let Some(started) = lock(&self.started).get(index) {
            let mut started = lock(started);
            if started.ended.is_none() {
                started.ended = Some(code);
            }
        }
    }

    /// Returns how many times the child started `index`-th was interrupted, and whether it
    /// was killed.
    #[must_use]
    pub fn signals(&self, index: usize) -> (usize, bool) {
        lock(&self.started)
            .get(index)
            .map_or((0, false), |started| {
                let started = lock(started);
                (started.interrupts, started.killed)
            })
    }

    /// Asks this process to terminate, as SIGTERM would.
    pub fn terminate(&self) {
        for token in lock(&self.terminations).iter() {
            token.cancel();
        }
    }
}

impl Spawner for SimSpawner {
    fn spawn(&self, command: &ProcessCommand) -> Result<Box<dyn Child>, PortError> {
        lock(&self.spawned).push(command.clone());
        let script = lock(&self.queue).pop_front().ok_or_else(|| {
            PortError::NotFound(Place::new(
                PortName::Process,
                Operation::Start,
                &command.program,
            ))
        })?;
        let state = Arc::new(Mutex::new(Started {
            ended: (!script.hold).then_some(script.code),
            ..Started::default()
        }));
        let mut started = lock(&self.started);
        started.push(Arc::clone(&state));
        let id = self
            .own_id
            .saturating_add(u32::try_from(started.len()).unwrap_or(u32::MAX));
        Ok(Box::new(SimChild {
            id,
            stdout: Some(script.stdout.clone().into_bytes()),
            script,
            state,
        }))
    }

    fn own_id(&self) -> u32 {
        self.own_id
    }

    fn current_exe(&self) -> Result<PathBuf, PortError> {
        Ok(self.exe.clone())
    }

    fn on_termination(&self, token: CancelToken) {
        lock(&self.terminations).push(token);
    }
}

/// A simulated child.
struct SimChild {
    id: u32,
    stdout: Option<Vec<u8>>,
    script: SimChildScript,
    state: Arc<Mutex<Started>>,
}

impl Child for SimChild {
    fn id(&self) -> u32 {
        self.id
    }

    fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
        self.stdout
            .take()
            .map(|bytes| Box::new(std::io::Cursor::new(bytes)) as Box<dyn Read + Send>)
    }

    fn try_wait(&mut self) -> Result<Option<Option<i32>>, PortError> {
        Ok(lock(&self.state).ended)
    }

    fn interrupt(&mut self) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        state.interrupts = state.interrupts.saturating_add(1);
        if state.ended.is_none() {
            state.ended = Some(self.script.interrupted_code);
        }
        Ok(())
    }

    fn kill(&mut self) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        state.killed = true;
        if state.ended.is_none() {
            state.ended = Some(None);
        }
        Ok(())
    }
}
