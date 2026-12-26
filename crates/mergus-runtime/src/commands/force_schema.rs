//! `mergus run --force-schema --reason <text>`: publishing despite the schema gate, its
//! findings reported as warnings followed by the reason (MG-REQ-0233).

use mergus_plan::GateError;
use mergus_publish::SCHEMA_GATE_FORCED;

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::table::{FORCE_SCHEMA, REASON};
use mergus_contracts::Diagnostic;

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
