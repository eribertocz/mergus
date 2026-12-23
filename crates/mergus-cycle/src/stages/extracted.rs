//! What the run report says of the extractions: of the PII detector's work (MG-REQ-0406), a
//! line per new column that passed and an `MG-1008` warning per column held; of the loads, a
//! line per name stored under a numbered raw name (MG-REQ-0408) and per file table no file
//! matches (MG-REQ-0452.5), and an `MG-0412` warning per table with very late rows
//! (MG-REQ-0420).

use mergus_contracts::Diagnostic;
use mergus_load::{Detected, LoadReport};

/// The report lines of the columns that passed, one each (MG-REQ-0406.3), and the warning of
/// each column held, which does not change the exit code (MG-REQ-0406.2).
pub(super) fn detected(detected: &Detected) -> (Vec<String>, Vec<Diagnostic>) {
    let lines = detected.passed.iter().map(ToString::to_string).collect();
    let warnings = detected
        .held
        .iter()
        .map(|held| Diagnostic::warning_of_code(held.code(), held.to_string()))
        .collect();
    (lines, warnings)
}

/// The report lines of the loads, one each, and the warning of each table with very late
/// rows, which does not change the exit code (MG-REQ-0420.2).
pub(super) fn loads(report: &LoadReport) -> (Vec<String>, Vec<Diagnostic>) {
    let lines = report.lines.iter().map(ToString::to_string).collect();
    let warnings = report
        .late
        .iter()
        .map(|late| Diagnostic::warning_of_code(late.code(), late.to_string()))
        .collect();
    (lines, warnings)
}
