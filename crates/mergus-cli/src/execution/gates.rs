//! Stage 4 of `mergus run` and `mergus backfill`: the gates this phase checks (MG-REQ-0720).

use mergus_cycle::plan_models;
use mergus_plan::{
    Blocked, Cleared, Gate, GateCheck, GateInput, GateReport, determinism, evaluate, type_passport,
};
use mergus_project::ReadProject;
use mergus_publish::ProjectPii;

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::Output;
use crate::run_report;

/// Stage 4: the gates this phase checks, the schema gate in stage 6, the others waiting. The
/// PII gate checks the gold columns of `pii` (MG-REQ-1036.1). A step that is not read-only
/// was already rejected at validation (MG-REQ-0308, MG-REQ-0374), so the SQL safety gate
/// finds nothing here.
pub(crate) fn stage4(read: &ReadProject, pii: &ProjectPii) -> Result<GateReport, CliError> {
    let models = plan_models(read);
    // A gate this phase does not check yet waits for the phase of MG-REQ-0720.1.
    let later = |phase: &str| GateCheck::NotApplicable {
        phase: phase.to_owned(),
    };
    let checks = Gate::ALL
        .into_iter()
        .filter(|gate| *gate != Gate::Credentials)
        .map(|gate| {
            let check = match gate {
                Gate::TypePassport => GateCheck::Checked(type_passport(&models)),
                Gate::Determinism => GateCheck::Checked(determinism(&models)),
                Gate::Pii => GateCheck::Checked(pii.gold_gate()),
                Gate::SqlSafety => GateCheck::Checked(Vec::new()),
                Gate::OutputContract => later("0.8"),
                Gate::StorageRules => later("0.11"),
                _ => GateCheck::InStage6,
            };
            (gate, check)
        })
        .collect();
    let input = GateInput {
        checks,
        ..GateInput::default()
    };
    evaluate(&input).map_err(|error| CliError::Internal(error.to_string()))
}

/// Stage 4 refused by a blocking gate, or cleared (MG-REQ-0720); the gates checked go to the
/// run report (MG-REQ-1106.4).
pub(super) fn gates(
    read: &ReadProject,
    pii: &ProjectPii,
    output: &mut Output<'_>,
) -> Result<Result<Cleared, Vec<Diagnostic>>, CliError> {
    let report = stage4(read, pii)?;
    output.planned(|planned| planned.gates = run_report::gates(&report));
    Ok(report.clear().map_err(|found| blocked(&found)))
}

/// One diagnostic per blocking error of `found`.
pub(super) fn blocked(found: &Blocked) -> Vec<Diagnostic> {
    found
        .errors()
        .iter()
        .map(|error| Diagnostic::of_code(error.code, error.to_string()))
        .collect()
}

/// One diagnostic per column of personal data that reaches gold in `pii` and that its model
/// does not allow, as the PII gate of [`stage4`] gives them (MG-REQ-1036.1).
pub(crate) fn gold_pii(pii: &ProjectPii) -> Vec<Diagnostic> {
    pii.gold_gate()
        .iter()
        .map(|error| Diagnostic::of_code(error.code, error.to_string()))
        .collect()
}
