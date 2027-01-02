//! What a run writes of its loads in the work folder, so that one that goes on with them does not
//! load again what already loaded (MG-REQ-0753.5): a run after one that was interrupted, one that
//! tries again what failed after the loads (MG-REQ-0736.5), and one that goes on without a table.

use std::path::{Path, PathBuf};

use mergus_ports::{FileSystem, PortError, Timestamp};
use serde_json::{Value, json};

use crate::CyclePorts;

/// How long the loads of a run are worth going on with: later, a table is old again.
const WORTH: i128 = 12 * 60 * 60 * 1_000_000_000;

/// Whether a run goes on with the loads of an earlier one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GoesOn {
    /// When that one was interrupted.
    #[default]
    Interrupted,
    /// Also when it ended, and its models were not published.
    Always,
    /// Never, and nothing is written of its loads: it loads only what it names.
    Never,
}

/// The file of the loads of the last run of `environment` in the folder `work`.
fn file(work: &Path, environment: &str) -> PathBuf {
    work.join(format!("loads-{environment}.json"))
}

/// Forgets the loads of the run of the environment of `ports` in the folder `work`: its models were
/// computed and published, so no run goes on with them.
///
/// # Errors
///
/// Fails when the work folder cannot be written.
pub fn forget_loads(ports: &CyclePorts<'_>, work: &Path) -> Result<(), PortError> {
    match ports.files.remove_file(&file(work, ports.env)) {
        Err(PortError::NotFound(_)) => Ok(()),
        removed => removed,
    }
}

/// The loads that a run makes now.
pub(super) struct Phase<'a> {
    files: &'a dyn FileSystem,
    file: PathBuf,
    /// When the first of the runs that go on with each other began; `None` writes nothing.
    started_at: Option<Timestamp>,
    /// A table that loaded well since then is not loaded again.
    pub(super) since: Option<Timestamp>,
}

impl<'a> Phase<'a> {
    /// Begins the loads of a run of `environment` in the folder `work`, at `now`.
    ///
    /// # Errors
    ///
    /// Fails when the work folder cannot be written.
    pub(super) fn begin(
        (files, work): (&'a dyn FileSystem, &Path),
        environment: &str,
        now: Timestamp,
        goes_on: GoesOn,
    ) -> Result<Self, PortError> {
        let file = file(work, environment);
        let mut phase = Self {
            files,
            file,
            started_at: None,
            since: None,
        };
        if goes_on == GoesOn::Never {
            return Ok(phase);
        }
        let earlier = phase.earlier()?.filter(|(started_at, ended)| {
            let resumed = goes_on == GoesOn::Always || !ended;
            let age = now.unix_nanos() - started_at.unix_nanos();
            resumed && (0..WORTH).contains(&age)
        });
        phase.since = earlier.map(|(started_at, _)| started_at);
        phase.started_at = Some(phase.since.unwrap_or(now));
        phase.write(false)?;
        Ok(phase)
    }

    /// When the loads of the last run began, and whether they ended; `None` when there are none
    /// that can be read.
    fn earlier(&self) -> Result<Option<(Timestamp, bool)>, PortError> {
        let bytes = match self.files.read(&self.file) {
            Ok(bytes) => bytes,
            Err(PortError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let read = |found: Value| {
            let nanos = found.get("started_at")?.as_str()?.parse().ok()?;
            Some((
                Timestamp::from_unix_nanos(nanos),
                found.get("ended")?.as_bool()?,
            ))
        };
        Ok(serde_json::from_slice(&bytes).ok().and_then(read))
    }

    /// Writes that every table was loaded or failed: only a run that asks goes on with them now.
    ///
    /// # Errors
    ///
    /// Fails when the work folder cannot be written.
    pub(super) fn end(self) -> Result<(), PortError> {
        self.write(true)
    }

    /// Writes when the loads began, as text, since JSON has no number that holds it, and whether
    /// they `ended`.
    fn write(&self, ended: bool) -> Result<(), PortError> {
        let Some(started_at) = self.started_at else {
            return Ok(());
        };
        let nanos = started_at.unix_nanos().to_string();
        let written = json!({ "started_at": nanos, "ended": ended }).to_string();
        self.files.write(&self.file, written.as_bytes())
    }
}
