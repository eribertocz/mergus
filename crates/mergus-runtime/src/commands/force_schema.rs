//! `mergus run --force-schema --reason <text>`: publishing despite the schema gate, its
//! findings reported as warnings followed by the reason (MG-REQ-0233).

use mergus_plan::GateError;
use mergus_publish::SCHEMA_GATE_FORCED;

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::table::{Command, FORCE_SCHEMA, REASON};
use mergus_contracts::Diagnostic;

/// The most characters a reason may have (MG-REQ-0233.1).
const MAX_REASON: usize = 500;

/// Fails when `invocation` gives one of `--force-schema` and `--reason` without the other,
/// or a reason that is empty, only white space or longer than [`MAX_REASON`] characters
/// (MG-REQ-0233.1). Only `run` takes them, which the table of commands enforces.
///
/// # Errors
///
/// Fails with [`CommandError::MissingArgument`] or [`CommandError::InvalidReason`], an invalid
/// command line (MG-REQ-0297).
pub(crate) fn check(invocation: &Invocation) -> Result<(), CommandError> {
    let missing = |argument| CommandError::MissingArgument {
        argument,
        command: Command::Run.name(),
    };
    match (invocation.flag(FORCE_SCHEMA), invocation.value(REASON)) {
        (false, None) => Ok(()),
        (true, None) => Err(missing(REASON)),
        (false, Some(_)) => Err(missing(FORCE_SCHEMA)),
        (true, Some(reason)) => {
            if reason.trim().is_empty() || reason.chars().count() > MAX_REASON {
                Err(CommandError::InvalidReason { limit: MAX_REASON })
            } else {
                Ok(())
            }
        }
    }
}

/// The reason `invocation` forces the schema gate with; `None` when it does not force it.
pub(crate) fn reason(invocation: &Invocation) -> Option<&str> {
    invocation
        .flag(FORCE_SCHEMA)
        .then(|| invocation.value(REASON))
        .flatten()
}

/// Reports on `output` each finding of the schema gate a run forces as an `MG-0209` warning,
/// then one `MG-0214` warning that holds `reason` (MG-REQ-0233.2). Each is journaled with the
/// run's actor as it is emitted (MG-REQ-0233.4). The warnings leave the exit code unchanged.
///
/// # Errors
///
/// Fails when a warning cannot be emitted or journaled.
pub(crate) fn report(
    output: &mut Output<'_>,
    findings: &[GateError],
    reason: &str,
) -> Result<(), CommandError> {
    for finding in findings {
        let warning = Diagnostic::warning_of_code(finding.code, finding.to_string());
        output.diagnostic(&warning)?;
    }
    let message = format!(
        "the schema gate was forced with `{FORCE_SCHEMA}`; {} finding(s) did not block; reason: {reason}",
        findings.len()
    );
    output.diagnostic(&Diagnostic::warning_of_code(SCHEMA_GATE_FORCED, message))?;
    Ok(())
}
