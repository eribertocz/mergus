//! What a person must be told of the files a load read, for its report.

use std::collections::BTreeMap;

use mergus_source::{ColumnStats, FileOptions};

use crate::file_prepare::{Prepared, VARCHAR};
use crate::file_rows::RawTypes;

/// The report lines of `files`, which the load reads with the raw `types`: those of each
/// workbook, then the cells that made a new column `VARCHAR` (MG-REQ-0461.4) and the whole
/// numbers Excel had rounded (MG-REQ-0461.3). `held` are the raw types before the load.
pub(crate) fn notices(
    options: &FileOptions,
    files: &[Prepared],
    held: Option<&RawTypes>,
    types: &RawTypes,
) -> Vec<String> {
    let mut lines: Vec<String> = files
        .iter()
        .filter_map(|file| file.workbook.as_ref())
        .flat_map(|(workbook, _)| workbook.notices.iter().cloned())
        .collect();
    let known = |raw: &String| held.is_some_and(|held| held.iter().any(|(name, _)| name == raw));
    let hides = |raw: &String| {
        files
            .iter()
            .any(|file| file.pseudonymized.iter().any(|(name, _)| name == raw))
    };
    let stats = joined(files);
    for (raw, data_type) in types {
        let Some(stats) = stats.get(raw) else {
            continue;
        };
        if stats.rounded.count > 0 {
            lines.push(format!(
                "column `{raw}` holds whole numbers of more than 15 digits, which Excel had \
                 already rounded: {}",
                stats.rounded
            ));
        }
        let decided = known(raw) || options.columns.contains_key(raw) || hides(raw);
        if let (false, VARCHAR, Some((kind, odd))) = (decided, data_type.as_str(), stats.odd()) {
            lines.push(format!(
                "column `{raw}` is VARCHAR, because these cells are not {kind} as the others: {odd}"
            ));
        }
    }
    lines
}

/// What each raw column holds over all of `files`.
pub(crate) fn joined(files: &[Prepared]) -> BTreeMap<String, ColumnStats> {
    let mut joined: BTreeMap<String, ColumnStats> = BTreeMap::new();
    for (raw, stats) in files.iter().flat_map(|file| &file.stats) {
        joined.entry(raw.clone()).or_default().join(stats);
    }
    joined
}

/// The visible sheets of `files` that hold a table and that `sheet` leaves out, each with its
/// file (MG-REQ-0462.5).
pub(crate) fn unread_sheets(files: &[Prepared]) -> Vec<(String, String)> {
    files
        .iter()
        .filter_map(|file| Some((&file.planned.file.path, file.workbook.as_ref()?)))
        .flat_map(|(path, (workbook, _))| {
            let sheets = workbook.unread.iter().cloned();
            sheets.map(move |sheet| (path.clone(), sheet))
        })
        .collect()
}
