//! `partition_by` in its deprecated form `<column>:<grain>`: the warning of each occurrence
//! (MG-REQ-0658.2), and the rewriting of `mergus migrate --project` as
//! `date_trunc('<grain>', <column>)`, which keeps every other byte.

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_ports::FileSystem;
use mergus_project::{DeprecatedPartition, deprecated_partitions};

use crate::UpkeepError;
use crate::finding::{deprecated_form, write_or_migrate};

/// The code of the warning of the deprecated form (MG-REQ-0658.2).
const DEPRECATED: &str = "MG-0641";

/// The warning of each deprecated form of the project at `root`, located at its line; none
/// when a file cannot be read, which the command itself reports.
pub(super) fn warnings(files: &dyn FileSystem, root: &Path) -> Vec<Diagnostic> {
    deprecated_partitions(files, root)
        .unwrap_or_default()
        .iter()
        .map(|found| {
            let message = format!(
                "`{}` line {}: key `{}` holds the deprecated form `<column>:<grain>`; write `{}`",
                found.path, found.line, found.key, found.by
            );
            let at = (found.path.as_str(), found.line);
            let form = format!("{} = \"{}\"", mergus_project::PARTITION_BY, found.by);
            deprecated_form(DEPRECATED, at, message, write_or_migrate(&form))
        })
        .collect()
}

/// The path of each file of the project at `root` that holds a deprecated form, relative to
/// it, and its text with the new form in its place.
///
/// # Errors
///
/// Fails with [`UpkeepError::Unreadable`] when a file cannot be read.
pub(super) fn rewritten(
    files: &dyn FileSystem,
    root: &Path,
) -> Result<BTreeMap<String, String>, UpkeepError> {
    let found = deprecated_partitions(files, root)
        .map_err(|error| UpkeepError::unreadable(&root.join("models"), &error))?;
    let mut by_file: BTreeMap<String, Vec<DeprecatedPartition>> = BTreeMap::new();
    for partition in found {
        by_file
            .entry(partition.path.clone())
            .or_default()
            .push(partition);
    }
    let mut texts = BTreeMap::new();
    for (path, partitions) in by_file {
        let file = root.join(&path);
        let bytes = files
            .read(&file)
            .map_err(|error| UpkeepError::unreadable(&file, &error))?;
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        // From the last one, so that the bytes of the others stay where they are.
        for partition in partitions.iter().rev() {
            text.replace_range(partition.span.clone(), &format!("\"{}\"", partition.by));
        }
        texts.insert(path, text);
    }
    Ok(texts)
}
