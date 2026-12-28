//! The error catalog in Spanish: one file per code with the headings and the list lines of the
//! English one (MG-REQ-1318.3).

use std::collections::BTreeSet;
use std::path::Path;

use crate::error_catalog::{CATALOG, TRANSLATION};
use crate::failure::Failure;
use crate::workspace;

/// Adds to `problems` each file that one language has and the other lacks, and each whose
/// headings and list lines differ.
///
/// # Errors
///
/// Fails if a folder or a file cannot be read.
pub(super) fn differences(root: &Path, problems: &mut Vec<String>) -> Result<(), Failure> {
    let english = root.join(CATALOG);
    let spanish = english.join(TRANSLATION);
    let (sources, translations) = (names(&english)?, names(&spanish)?);
    for name in sources.union(&translations) {
        let (source, translation) = (english.join(name), spanish.join(name));
        if !translations.contains(name) {
            let shown = workspace::show(root, &translation);
            problems.push(format!("{shown}: is missing"));
        } else if !sources.contains(name) {
            let shown = workspace::show(root, &translation);
            problems.push(format!("{shown}: is the file of no code"));
        } else {
            let (source, translated) = (workspace::read(&source)?, workspace::read(&translation)?);
            if fixed(&source) != fixed(&translated) {
                let shown = workspace::show(root, &translation);
                problems.push(format!(
                    "{shown}: its headings and list lines are not those of the English file"
                ));
            }
        }
    }
    Ok(())
}

/// The names of the files of `dir`.
fn names(dir: &Path) -> Result<BTreeSet<String>, Failure> {
    if !dir.is_dir() {
        return Ok(BTreeSet::new());
    }
    let files = workspace::sorted_entries(dir)?.into_iter();
    let names = files.filter(|path| path.is_file()).filter_map(|path| {
        let name = path.file_name()?.to_str()?;
        name.ends_with(".md").then(|| name.to_owned())
    });
    Ok(names.collect())
}

/// The lines of a file that are the same in every language: its headings, and the list lines
/// before the first section.
fn fixed(text: &str) -> Vec<&str> {
    let mut in_section = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        in_section |= line.starts_with("## ");
        if line.starts_with('#') || (!in_section && line.starts_with("- ")) {
            lines.push(line.trim_end());
        }
    }
    lines
}
