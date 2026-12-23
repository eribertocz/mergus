//! The durations, windows and delete columns in a deprecated form: the warning of each one,
//! and the rewriting of `mergus migrate --project`, which keeps every other byte
//! (MG-REQ-0384.4).

use mergus_project::{DeprecatedValue, deprecated_values};

use super::TextFile;
use crate::upkeep::Finding;
use crate::upkeep::finding::write_or_migrate;

/// The code of the warning of the deprecated forms (MG-REQ-0384.4).
const DEPRECATED: &str = "MG-0316";

/// The deprecated values of `file`, in the order it writes them.
fn values(file: &TextFile) -> Vec<DeprecatedValue> {
    deprecated_values(file.kind, &file.path, &file.text)
}

/// The warning of each deprecated value of `file`, located at its line.
pub(super) fn warnings(file: &TextFile) -> Vec<Finding> {
    values(file)
        .iter()
        .map(|found| {
            let message = format!(
                "`{}` line {}: key `{}` holds a value in a deprecated form; write `{}`",
                found.path, found.line, found.key, found.form
            );
            let at = (found.path.as_str(), found.line);
            Finding::deprecated(DEPRECATED, at, message, write_or_migrate(&found.form))
        })
        .collect()
}

/// Writes each deprecated value of `file` in its new form, and returns whether it held one.
pub(super) fn rewritten(file: &mut TextFile) -> bool {
    let found = values(file);
    // From the last one, so that the bytes of the others stay where they are.
    for value in found.iter().rev() {
        file.text.replace_range(value.span.clone(), &value.form);
    }
    !found.is_empty()
}
