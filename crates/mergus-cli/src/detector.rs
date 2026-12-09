//! What the run report says of the PII detector's work on the extractions (MG-REQ-0406): a
//! line per new column that passed, and an `MG-1008` warning per column held.

use std::fmt::Write as _;

use mergus_runtime::Detected;

use crate::diagnostic::Diagnostic;

/// The report lines of the columns that passed, one each (MG-REQ-0406.3), and the warning of
/// each column held, which does not change the exit code (MG-REQ-0406.2).
pub(crate) fn report(detected: &Detected) -> (String, Vec<Diagnostic>) {
    let mut text = String::new();
    for passed in &detected.passed {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{passed}");
    }
    let warnings = detected
        .held
        .iter()
        .map(|held| Diagnostic::warning_of_code(held.code(), held.to_string()))
        .collect();
    (text, warnings)
}
