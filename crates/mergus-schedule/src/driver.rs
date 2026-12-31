//! The loop of `mergus schedule` (MG-REQ-0748): one scheduler per environment and ops
//! directory, a tick at second 0 of every minute, at most one child run at a time, and the
//! signals that stop it.

use mergus_contracts::{Text, text};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use mergus_load::SourceCheck;
use mergus_ports::{
    CancelToken, Child, Clock, FileLock, FileSystem, ProcessCommand, Random, Spawner, Timestamp,
};
use serde_json::Value;

use super::child::{next_minute, start_error, stream};
use super::decision::{TableDecision, ran};
use super::outcome;
use super::state::{InProgress, ScheduleFiles, ScheduleState};
use super::tick::{Tick, due_checks, recorded, tick};
use super::{ScheduleError, ScheduleWorld};

/// How often the loop looks at its child and its signals.
const POLL: Duration = Duration::from_millis(200);
/// The exit code of a scheduler stopped by a second Ctrl-C or a termination signal.
const CANCELLED: u8 = 7;

/// The ports of the scheduler.
#[derive(Clone, Copy)]
pub struct SchedulerPorts<'a> {
    /// The work folder, with the lock of the scheduler.
    pub files: &'a dyn FileSystem,
    /// The `Clock` port, whose minutes the ticks follow.
    pub clock: &'a dyn Clock,
    /// Starts the runs.
    pub spawner: &'a dyn Spawner,
    /// Draws the factor of the wait before a retry (MG-REQ-0736.1).
    pub random: &'a dyn Random,
}

/// The signals the scheduler obeys (MG-REQ-0748.6).
#[derive(Clone, Debug, Default)]
pub struct Signals {
    /// Set by the first Ctrl-C: start no new run, wait for the child, exit with 0.
    pub interrupt: CancelToken,
    /// Set by the second Ctrl-C: cancel the child, exit with 7.
    pub interrupt_again: CancelToken,
    /// Set by a termination request: cancel the child at once, exit with 7.
    pub terminate: CancelToken,
}

/// Where the scheduler prints.
pub trait ScheduleOutput {
    /// One line of a decision, without `--json` (MG-REQ-0748.5).
    fn decision(&mut self, line: &Text);
    /// One line of the event stream of a run it started, with `--json`.
    fn event(&mut self, line: &str);
}

/// The scheduler of one environment.
pub struct Scheduler<'a> {
    /// Its ports.
    pub ports: SchedulerPorts<'a>,
    /// What it asks of the project.
    pub world: &'a dyn ScheduleWorld,
    /// Its schedule.
    pub files: ScheduleFiles<'a>,
    /// The project root, where its runs start.
    pub root: PathBuf,
    /// This machine.
    pub host: String,
    /// Whether it prints the event streams of its runs.
    pub json: bool,
    /// The options every run it starts gets after `--json`, such as `--lang <lang>`.
    pub run_options: Vec<String>,
}

/// The child run in progress.
struct Running {
    child: Box<dyn Child>,
    lines: mpsc::Receiver<String>,
    interrupted: bool,
}

/// The run to start.
struct Wanted {
    reasons: Vec<String>,
    selection: Vec<String>,
    retries_left: u32,
    /// Whether it is a `mergus load`.
    loads: bool,
}

impl Scheduler<'_> {
    /// Runs the schedule until it is stopped, and returns its exit code: 0 after the first
    /// Ctrl-C once its child ended, 7 after a second Ctrl-C or a termination request.
    ///
    /// # Errors
    ///
    /// Fails with [`ScheduleError::Running`] when another scheduler of the environment holds
    /// its lock, and with [`ScheduleError::State`] when the state cannot be used.
    pub fn run(
        &self,
        signals: &Signals,
        out: &mut dyn ScheduleOutput,
    ) -> Result<u8, ScheduleError> {
        let _held = self.lock()?;
        let mut foreign = self.recover(out)?;
        let mut running: Option<Running> = None;
        let mut next_tick = next_minute(self.ports.clock.now());
        loop {
            if let Some(run) = running.as_mut() {
                self.drain(run, out)?;
                if let Some(code) = run.child.try_wait().map_err(start_error)? {
                    self.drain_to_end(run, out)?;
                    self.ended(code, out)?;
                    running = None;
                }
            }
            if signals.terminate.is_cancelled()
                || (signals.interrupt_again.is_cancelled() && running.is_some())
            {
                if let Some(run) = running.as_mut().filter(|run| !run.interrupted) {
                    run.child.interrupt().map_err(start_error)?;
                    run.interrupted = true;
                }
                if running.is_none() {
                    return Ok(CANCELLED);
                }
            } else if signals.interrupt.is_cancelled() && running.is_none() {
                return Ok(if signals.interrupt_again.is_cancelled() {
                    CANCELLED
                } else {
                    0
                });
            }
            let now = self.ports.clock.now();
            if now >= next_tick && !signals.interrupt.is_cancelled() {
                next_tick = next_minute(now);
                let started = self.tick(now, running.is_some(), &mut foreign, out)?;
                if let Some(run) = started {
                    running = Some(run);
                }
            }
            self.ports.clock.sleep(POLL);
        }
    }

    /// Takes the lock of the one scheduler of the environment and writes this host and
    /// process id in it (MG-REQ-0748.2).
    fn lock(&self) -> Result<FileLock, ScheduleError> {
        let files = self.ports.files;
        let path = self.files.scheduler_lock();
        let failed = |error: mergus_ports::PortError| ScheduleError::State(error.text());
        files.create_dir_all(&self.files.dir).map_err(failed)?;
        let Some(held) = files.lock(&path).map_err(failed)? else {
            let written = files
                .read(&path)
                .ok()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            let mut words = written.as_deref().unwrap_or_default().split_whitespace();
            let host = words.next().map(str::to_owned);
            let pid = words.next().map(str::to_owned);
            return Err(ScheduleError::Running {
                environment: self.files.environment.clone(),
                host,
                pid,
            });
        };
        let who = format!("{} {}\n", self.host, self.ports.spawner.own_id());
        // A system whose locks forbid writing to a locked file keeps it empty; the lock alone
        // is the guarantee.
        drop(files.write(&path, who.as_bytes()));
        Ok(held)
    }

    /// Counts a run recorded in progress that has no `run_id`, or whose run is not alive, as
    /// one failed run; returns the `run_id` of one still alive (MG-REQ-0749.3).
    fn recover(&self, out: &mut dyn ScheduleOutput) -> Result<Option<String>, ScheduleError> {
        let world = self.world;
        let (alive, warning) = self.update(|state| {
            let run = state.run_in_progress.take()?;
            match run.run_id.as_deref() {
                Some(run_id) if world.run_alive(run_id) => {
                    let alive = run.run_id.clone();
                    state.run_in_progress = Some(run);
                    alive
                }
                _ => {
                    // MG-REQ-0737.2: a crashed run whose `run_id` was seen is the last run.
                    if run.run_id.is_some() {
                        state.last_run_id.clone_from(&run.run_id);
                    }
                    // MG-REQ-0737.4: what only loads says nothing of the models.
                    if !run.loads {
                        state.failed_runs = state.failed_runs.saturating_add(1);
                    }
                    None
                }
            }
        })?;
        if let Some(warning) = warning {
            out.decision(&warning);
        }
        Ok(alive)
    }

    pub(super) fn update<R>(
        &self,
        change: impl FnMut(&mut ScheduleState) -> R,
    ) -> Result<(R, Option<Text>), ScheduleError> {
        self.files.update(change)
    }

    /// One tick at `now`; returns the run it started.
    fn tick(
        &self,
        now: Timestamp,
        child: bool,
        foreign: &mut Option<String>,
        out: &mut dyn ScheduleOutput,
    ) -> Result<Option<Running>, ScheduleError> {
        let schedule = match self.world.schedule() {
            Ok(schedule) => schedule,
            Err(message) => {
                out.decision(&text!("schedule-no-project", message));
                return Ok(None);
            }
        };
        // MG-REQ-0748.3: the pause first, then the breaches.
        self.brake(&schedule, out)?;
        let fresh = self.fresh(now, out);
        self.breaches(&fresh, out);
        let gold = self.gold(out);
        if foreign
            .as_deref()
            .is_some_and(|run_id| !self.world.run_alive(run_id))
        {
            *foreign = None;
            self.update(|state| state.run_in_progress = None)?;
        }
        let leased = !child && foreign.is_none() && self.world.live_lease(now).is_some();
        let busy = child || foreign.is_some() || leased;
        let checks = self.source_checks(&schedule, now)?;
        let input = Tick {
            now,
            schedule: &schedule,
            fresh: &fresh,
            busy,
            leased,
            gold: &gold,
        };
        let (decision, _) = self.update(|state| tick(state, &input, &checks))?;
        for line in &decision.lines {
            out.decision(line);
        }
        let Some((reasons, selection)) = decision.start else {
            return Ok(None);
        };
        let wanted = Wanted {
            reasons,
            selection,
            retries_left: decision.retries_left,
            loads: decision.loads,
        };
        self.start(now, wanted, &decision.reached, out).map(Some)
    }

    /// The checks of the `source` triggers due at `now`, done without the state lock
    /// (MG-REQ-0750.2).
    fn source_checks(
        &self,
        schedule: &mergus_project::Schedule,
        now: Timestamp,
    ) -> Result<BTreeMap<String, SourceCheck>, ScheduleError> {
        let read = self.files.read()?;
        Ok(due_checks(&read, schedule, now)
            .into_iter()
            .map(|(name, source, previous)| (name, self.world.check_source(&source, &previous)))
            .collect())
    }

    /// `mergus run --env <environment> --json --retries-left <n>`, then the run options and its
    /// selection, with the scheduler's own executable (MG-REQ-0748.4); or `mergus load`, which
    /// tries again by itself (MG-REQ-0736.5).
    fn command(&self, wanted: &Wanted) -> Result<ProcessCommand, ScheduleError> {
        let exe = self.ports.spawner.current_exe().map_err(start_error)?;
        let name = if wanted.loads { "load" } else { "run" };
        let environment = self.files.environment.as_str();
        let args = [name, "--env", environment, "--json"].map(str::to_owned);
        let mut args = args.to_vec();
        if !wanted.loads {
            args.extend(["--retries-left".to_owned(), wanted.retries_left.to_string()]);
        }
        args.extend(self.run_options.iter().cloned());
        args.extend(wanted.selection.iter().cloned());
        Ok(ProcessCommand {
            program: exe.display().to_string(),
            args,
            current_dir: Some(self.root.clone()),
            ..ProcessCommand::default()
        })
    }

    /// Starts the run that is `wanted` (MG-REQ-0748.4) and records it in progress, with the
    /// tables it reaches as run.
    fn start(
        &self,
        now: Timestamp,
        wanted: Wanted,
        reached: &[String],
        out: &mut dyn ScheduleOutput,
    ) -> Result<Running, ScheduleError> {
        let command = self.command(&wanted)?;
        let Wanted {
            reasons,
            selection,
            retries_left,
            loads,
        } = wanted;
        let mut child = self.ports.spawner.spawn(&command).map_err(start_error)?;
        let pid = child.id();
        let shown = reasons.iter().map(|reason| recorded(reason)).collect();
        self.update(|state| {
            ran(state, reached, now, &reasons);
            state.run_in_progress = Some(InProgress {
                pid,
                started_at: now,
                run_id: None,
                reasons: reasons.clone(),
                selection: selection.clone(),
                retries_left,
                loads,
                loads_failed: false,
            });
        })?;
        let lines = stream(child.as_mut());
        let reasons = mergus_contracts::Value::Listed(shown, "; ");
        let selection = selection.join(" ");
        out.decision(&match (loads, selection.is_empty()) {
            (true, true) => text!("schedule-loading", reasons),
            (true, false) => text!("schedule-loading-some", selection, reasons),
            (false, true) => text!("schedule-started", reasons),
            (false, false) => text!("schedule-started-selection", selection, reasons),
        });
        Ok(Running {
            child,
            lines,
            interrupted: false,
        })
    }

    /// Passes the lines the child wrote so far on, and records its `run_id`.
    fn drain(&self, run: &Running, out: &mut dyn ScheduleOutput) -> Result<(), ScheduleError> {
        while let Ok(line) = run.lines.try_recv() {
            self.line(&line, out)?;
        }
        Ok(())
    }

    /// Passes every line left on, once the child ended.
    fn drain_to_end(
        &self,
        run: &Running,
        out: &mut dyn ScheduleOutput,
    ) -> Result<(), ScheduleError> {
        loop {
            match run.lines.recv_timeout(POLL) {
                Ok(line) => self.line(&line, out)?,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // A grandchild may hold the pipe open; the run itself has ended.
                    return Ok(());
                }
            }
        }
    }

    fn line(&self, line: &str, out: &mut dyn ScheduleOutput) -> Result<(), ScheduleError> {
        let event = serde_json::from_str::<Value>(line).unwrap_or_default();
        if event["failed_part"] == "loads" {
            self.update(|state| {
                if let Some(run) = state.run_in_progress.as_mut() {
                    run.loads_failed = true;
                }
            })?;
        }
        let run_id = event["run_id"].as_str().map(str::to_owned);
        let started = run_id.filter(|_| event["type"] == "run_started");
        if let Some(run_id) = started {
            self.update(|state| {
                let Some(run) = state.run_in_progress.as_mut() else {
                    return;
                };
                run.run_id = Some(run_id.clone());
                // The tables the run was started for carry its `run_id` (MG-REQ-0740.1).
                for decision in state.decisions.values_mut() {
                    if let TableDecision::Ran { at, run_id: id, .. } = decision
                        && *at == run.started_at
                    {
                        *id = Some(run_id.clone());
                    }
                }
            })?;
        }
        if self.json {
            out.event(line);
        }
        Ok(())
    }

    /// Records the end of the child with `code`: a retry planned, or the count of failed runs
    /// (MG-REQ-0736, MG-REQ-0737.1).
    fn ended(&self, code: Option<i32>, out: &mut dyn ScheduleOutput) -> Result<(), ScheduleError> {
        let now = self.ports.clock.now();
        let random = self.ports.random;
        let (lines, _) = self.update(|state| outcome::ended(state, code, now, random))?;
        for line in &lines {
            out.decision(line);
        }
        Ok(())
    }
}
