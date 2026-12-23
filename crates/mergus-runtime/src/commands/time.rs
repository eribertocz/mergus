//! The instant a command starts, read from its clock.

use mergus_plan::Instant;
use mergus_ports::Clock;

use crate::commands::error::CliError;

/// The instant a run or a plan starts, read once from `clock` (MG-REQ-0655.1): the plan
/// reads no clock (MG-REQ-0004).
///
/// # Errors
///
/// Fails with [`CliError::Internal`] when the clock is out of the range of an instant.
pub fn run_start(clock: &dyn Clock) -> Result<Instant, CliError> {
    let seconds = clock.now().unix_nanos().div_euclid(1_000_000_000);
    i64::try_from(seconds)
        .ok()
        .and_then(Instant::from_unix_seconds)
        .ok_or_else(|| CliError::Internal("the clock is out of range".to_owned()))
}
