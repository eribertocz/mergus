//! Step 3 of stage 6: Menura's integrity checks on the committed version. A check passes on
//! zero rows, and only the number of rows it returns is reported (MG-REQ-0234); a check that
//! errors or runs past the time limit is omitted and reported as a warning (MG-REQ-0235).

use std::fmt::Write as _;
use std::thread;
use std::time::Duration;

use arrow::array::RecordBatch;
use mergus_contracts::generated::mergus_events_v1::MergusEventsSeverity;
use mergus_menura::{Check, CheckKind, bind};
use mergus_ports::{CancelToken, Clock, DatabaseConnection, PortError, SqlText, SqlValue};

use crate::StepFailure;

/// The code of a defect of Mergus (MG-1304).
const INTERNAL: &str = "MG-1304";

/// The code of an integrity check that could not run: a warning, exit code 0 (MG-REQ-0235.1).
pub const CHECK_OMITTED: &str = "MG-0210";

/// The code of a publication blocked by a failed integrity check under `strict_integrity`
/// (MG-REQ-0805.1).
pub const INTEGRITY_BLOCKED: &str = "MG-0805";

/// How long a check may run before it is cancelled and has timed out (MG-REQ-0235.2).
pub const CHECK_TIME_LIMIT: Duration = Duration::from_secs(600);

/// How a check that ran ended, as the `status` of its `quality_result` event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    /// It returned no row.
    Passed,
    /// It returned rows: violations.
    Failed,
}

impl CheckStatus {
    /// Passed on zero rows, failed otherwise.
    fn of(rows: i64) -> Self {
        if rows == 0 {
            Self::Passed
        } else {
            Self::Failed
        }
    }

    /// The status as `quality_result` and `catalog_state` spell it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
        }
    }
}

/// The result of a check that ran: the `quality_result` event of the check, whose `test` is
/// `check_id` and whose `model` is `target`. No returned row is kept (MG-REQ-0234.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckResult {
    /// The check.
    pub check_id: String,
    /// The relation it verifies.
    pub target: String,
    /// What it verifies.
    pub kind: CheckKind,
    /// The hash of its definition.
    pub definition_hash: String,
    /// The relations it read, each at its pinned version.
    pub sources: Vec<String>,
    /// Passed on zero rows, failed otherwise.
    pub status: CheckStatus,
    /// The number of rows it returned.
    pub failing_rows: i64,
}

/// Why a check could not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OmitCause {
    /// Its query failed, with the database's message.
    Error(String),
    /// Its query did not finish in time.
    Timeout,
}

/// A check, or the build of a summary, that could not run: omitted from `catalog_state`,
/// reported as a warning (MG-REQ-0235.1, MG-REQ-0237.9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OmittedCheck {
    /// The check.
    pub check_id: String,
    /// The relation it verifies.
    pub target: String,
    /// Why it could not run.
    pub cause: OmitCause,
    /// Whether it is the build of the summary `target`, not the check.
    pub build: bool,
}

impl OmittedCheck {
    /// Its code, [`CHECK_OMITTED`].
    #[must_use]
    pub fn code(&self) -> &'static str {
        CHECK_OMITTED
    }

    /// The severity of its `diagnostic` event: a warning, which does not change the exit
    /// code.
    #[must_use]
    pub fn severity(&self) -> MergusEventsSeverity {
        MergusEventsSeverity::Warning
    }

    /// Its message, naming the check, its relation and the cause.
    #[must_use]
    pub fn message(&self) -> String {
        let (cause, detail) = match &self.cause {
            OmitCause::Error(message) => ("error", message.as_str()),
            OmitCause::Timeout => ("timeout", "its query ran longer than 10 minutes"),
        };
        let what = if self.build {
            format!(
                "the build of the summary `{}` (check `{}`)",
                self.target, self.check_id
            )
        } else {
            format!(
                "the integrity check `{}` of `{}`",
                self.check_id, self.target
            )
        };
        format!("{what} could not run ({cause}): {detail}; it is omitted and the rest publishes")
    }
}

/// What a check reports as it ends.
#[derive(Clone, Copy, Debug)]
pub enum CheckEvent<'a> {
    /// A `quality_result` event.
    Result(&'a CheckResult),
    /// A `diagnostic` event of severity `warning`.
    Omitted(&'a OmittedCheck),
}

/// The checks of a publication: those that ran, in order, and those omitted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Integrity {
    /// The checks that ran, which `catalog_state` lists.
    pub results: Vec<CheckResult>,
    /// The checks that could not run, which it omits.
    pub omitted: Vec<OmittedCheck>,
}

impl Integrity {
    /// The failure of a publication under `strict_integrity = true` (MG-REQ-0805.1): every
    /// check that returned rows, with its relation and its number of returned rows, under
    /// [`INTEGRITY_BLOCKED`]. `None` when no check failed; an omitted check never blocks.
    #[must_use]
    pub fn strict_failure(&self) -> Option<StepFailure> {
        let failed: Vec<&CheckResult> = self
            .results
            .iter()
            .filter(|result| result.status == CheckStatus::Failed)
            .collect();
        let first = failed.first()?;
        let mut message = String::new();
        for result in &failed {
            let _ = writeln!(
                message,
                "the integrity check `{}` of `{}` returned {} rows",
                result.check_id, result.target, result.failing_rows
            );
        }
        message.push_str("nothing was published: strict_integrity is true");
        Some(StepFailure {
            name: first.check_id.clone(),
            code: Some(INTEGRITY_BLOCKED),
            message,
        })
    }
}

/// Where the checks run: a connection on which each source name reads its pinned version
/// ([`crate::pin_sources`], MG-REQ-0234.3), the clock that times each check, and the run's
/// cancel token.
pub struct CheckSession<'a> {
    /// The connection, with the pipeline identity and no row policies.
    pub connection: &'a mut dyn DatabaseConnection,
    /// The clock of the time limit.
    pub clock: &'a dyn Clock,
    /// The run's token: cancelling it fails the step instead of omitting a check.
    pub cancel: &'a CancelToken,
}

/// Runs, in order, every check of `checks` whose kind is not `summary`, which step 4 runs
/// after building its summary (MG-REQ-0901, MG-REQ-0237.6), each with its parameters bound
/// by position and its SQL unchanged (MG-REQ-0234.1, MG-REQ-0234.3). A check passes when it returns zero rows; only the number
/// of rows is kept (MG-REQ-0234.2). A check whose query errors, or runs longer than
/// [`CHECK_TIME_LIMIT`] and is cancelled, is omitted, and the rest still run (MG-REQ-0235).
/// `report` gets each event in order.
///
/// # Errors
///
/// Fails, naming the check, when its parameters cannot be bound or the run is cancelled.
pub fn run_checks(
    session: &mut CheckSession<'_>,
    checks: &[Check],
    report: &mut dyn FnMut(CheckEvent<'_>),
) -> Result<Integrity, StepFailure> {
    let mut integrity = Integrity::default();
    for check in checks.iter().filter(|check| !check.is_summary()) {
        // A cancelled run ends as cancelled, not with this failure (MG-REQ-0905.4); a
        // parameter Mergus cannot bind is a defect of Mergus.
        let failed = |message: String| StepFailure {
            name: check.check_id.clone(),
            code: Some(INTERNAL),
            message,
        };
        let params = bind(&check.parameters)
            .map_err(|error| failed(format!("internal error: the check {error}")))?;
        let counted = timed(session, |db| {
            count_rows(db, &SqlText::external(&check.sql), &params)
        });
        match counted {
            Ok(failing_rows) => {
                let result = CheckResult {
                    check_id: check.check_id.clone(),
                    target: check.target.clone(),
                    kind: check.kind,
                    definition_hash: check.definition_hash.clone(),
                    sources: check.sources.clone(),
                    status: CheckStatus::of(failing_rows),
                    failing_rows,
                };
                report(CheckEvent::Result(&result));
                integrity.results.push(result);
            }
            Err(Ended::Cancelled) => return Err(failed(PortError::Cancelled.to_string())),
            Err(Ended::Omitted(cause)) => {
                let omitted = OmittedCheck {
                    check_id: check.check_id.clone(),
                    target: check.target.clone(),
                    cause,
                    build: false,
                };
                report(CheckEvent::Omitted(&omitted));
                integrity.omitted.push(omitted);
            }
        }
    }
    Ok(integrity)
}

/// How a check query ended without a result.
pub(crate) enum Ended {
    /// The run was cancelled.
    Cancelled,
    /// The check errored or timed out.
    Omitted(OmitCause),
}

/// How often the watcher of a check looks at the clock and the run's token.
const POLL: Duration = Duration::from_millis(100);

/// Runs `query` on the session's connection with a watcher that cancels it after
/// [`CHECK_TIME_LIMIT`], or when the run is cancelled (MG-REQ-0235.2), then gives the
/// connection back the run's token.
pub(crate) fn timed<T>(
    session: &mut CheckSession<'_>,
    query: impl FnOnce(&mut dyn DatabaseConnection) -> Result<T, PortError>,
) -> Result<T, Ended> {
    let check = CancelToken::new();
    let done = CancelToken::new();
    let timed_out = CancelToken::new();
    session.connection.interrupt_on(&check);
    let (clock, run) = (session.clock, session.cancel);
    let result = thread::scope(|scope| {
        scope.spawn(|| {
            let start = clock.monotonic().elapsed();
            while !done.is_cancelled() {
                if run.is_cancelled() {
                    check.cancel();
                    break;
                }
                if clock.monotonic().elapsed().saturating_sub(start) >= CHECK_TIME_LIMIT {
                    timed_out.cancel();
                    check.cancel();
                    break;
                }
                clock.sleep(POLL);
            }
        });
        let result = query(&mut *session.connection);
        done.cancel();
        result
    });
    session.connection.interrupt_on(run);
    match result {
        Ok(rows) => Ok(rows),
        Err(_) if timed_out.is_cancelled() => Err(Ended::Omitted(OmitCause::Timeout)),
        Err(PortError::Cancelled) if run.is_cancelled() => Err(Ended::Cancelled),
        Err(PortError::TimedOut { .. }) => Err(Ended::Omitted(OmitCause::Timeout)),
        Err(error) => Err(Ended::Omitted(OmitCause::Error(error.to_string()))),
    }
}

/// The number of rows the query returns, counted batch by batch: no row is kept.
pub(crate) fn count_rows(
    connection: &mut dyn DatabaseConnection,
    sql: &SqlText,
    params: &[SqlValue],
) -> Result<i64, PortError> {
    let mut rows: usize = 0;
    connection.query_arrow_each(sql, params, &mut |batch: RecordBatch| {
        rows = rows.saturating_add(batch.num_rows());
        Ok(())
    })?;
    Ok(i64::try_from(rows).unwrap_or(i64::MAX))
}
