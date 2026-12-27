//! `mergus run --force-schema --reason <text>`: publishing despite the schema gate, its
//! findings reported as warnings followed by the reason (MG-REQ-0233).

use mergus_plan::GateError;
use mergus_publish::SCHEMA_GATE_FORCED;

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::table::{FORCE_SCHEMA, REASON};
use mergus_contracts::{Diagnostic, Text, text};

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
        let warning =
            Diagnostic::warning_of_code(finding.code, Text::verbatim(finding.to_string()));
        output.diagnostic(&warning)?;
    }
    recorded(output, findings.len(), reason)
}

/// Reports on `output` that the run goes on without the semantic model its environment was
/// published with, `lost`, as a warning, then `reason` (MG-REQ-0751.4).
///
/// # Errors
///
/// Fails as [`report`] does.
pub(crate) fn report_lost(
    output: &mut Output<'_>,
    lost: &Diagnostic,
    reason: &str,
) -> Result<(), CommandError> {
    output.diagnostic(&Diagnostic::warning_of_code(
        lost.code,
        lost.message.clone(),
    ))?;
    recorded(output, 1, reason)
}

/// The warning that holds the `reason` that `findings` of the schema gate did not block for.
fn recorded(output: &mut Output<'_>, findings: usize, reason: &str) -> Result<(), CommandError> {
    let message = text!(
        "runtime-schema-forced",
        option = FORCE_SCHEMA,
        findings,
        reason
    );
    output.diagnostic(&Diagnostic::warning_of_code(SCHEMA_GATE_FORCED, message))?;
    Ok(())
}
