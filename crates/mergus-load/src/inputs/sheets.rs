//! What the report of a run says of the columns and the sheets of its files that nothing gives or
//! reads (MG-REQ-0456.4, MG-REQ-0462.5).

use std::path::{Component, Path, PathBuf};

use mergus_project::Source;
use mergus_source::{DeclaredTable, declared_tables, file_options};

use super::planned::file_location;
use crate::FileOutcome;

/// The report lines of the load `outcome` of `table` of `source`, in the project at `root` with
/// `sources`.
pub(crate) fn lines(
    (root, sources): (&Path, &[Source]),
    (source, table): (&Source, &DeclaredTable),
    outcome: &FileOutcome,
) -> Vec<String> {
    let mut lines: Vec<String> = outcome.no_match.iter().cloned().collect();
    lines.extend(outcome.renumbered.iter().map(ToString::to_string));
    lines.extend(outcome.notices.iter().cloned());
    lines.extend(outcome.missing_columns.iter().map(lacks));
    let found = &outcome.unread_sheets;
    lines.extend(unread(root, sources, (source, table), found));
    lines
}

/// The report line of a file that lacks raw columns (MG-REQ-0456.4).
fn lacks((file, columns): &(String, Vec<String>)) -> String {
    format!(
        "{file}: has no column `{}`; its rows hold NULL there",
        columns.join("`, `")
    )
}

/// The report lines of the sheets `found`, each with its file, that `table` of `source` leaves
/// out: those that no table of `sources` reads (MG-REQ-0462.5).
fn unread(
    root: &Path,
    sources: &[Source],
    (source, table): (&Source, &DeclaredTable),
    found: &[(String, String)],
) -> Vec<String> {
    let place = |source: &Source, file: &str| {
        let location = file_location(source).unwrap_or_default();
        plain(&root.join(location).join(file))
    };
    let read = |file: &str, sheet: &str| {
        let path = place(source, file);
        sources
            .iter()
            .filter(|other| file_location(other).is_some())
            .any(|other| {
                let Ok(relative) = path.strip_prefix(place(other, "")) else {
                    return false;
                };
                let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
                declared_tables(other).iter().any(|table| {
                    file_options(other, &table.name)
                        .is_some_and(|options| options.reads_sheet(&parts.join("/"), sheet))
                })
            })
    };
    let chosen = file_options(source, &table.name)
        .map(|options| options.excel.sheets)
        .unwrap_or_default();
    found
        .iter()
        .filter(|(file, sheet)| !read(file, sheet))
        .map(|(file, sheet)| {
            let every: Vec<&String> = chosen.iter().chain([sheet]).collect();
            // A JSON list of strings is a TOML one.
            let line = serde_json::json!(every);
            format!(
                "{file}: sheet `{sheet}` holds a table that nothing reads; to add it to `{}`, set \
                 `sheet = {line}`",
                table.name
            )
        })
        .collect()
}

/// `path` without `.` and with each `..` resolved by its text.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mergus_adapter::VersionRef;
    use mergus_project::{ConfigFile, Source};
    use mergus_source::declared_tables;
    use serde_json::{Value, json};

    use super::lines;
    use crate::{FileOutcome, LoadMode};

    /// The source `name` at `location` with the table `t` of Excel files.
    fn source(name: &str, location: &str, sheet: &str) -> Source {
        let table = json!({ "path": "**/*.xlsx", "format": "excel", "sheet": sheet });
        let value: Value =
            json!({ "kind": "files", "location": location, "tables": { "t": table } });
        Source {
            name: name.to_owned(),
            file: ConfigFile {
                path: format!("sources/{name}.toml"),
                canonical: value.to_string(),
                value,
            },
        }
    }

    /// What a load that read one workbook tells.
    fn outcome() -> FileOutcome {
        FileOutcome {
            load_id: "load".to_owned(),
            resumed: false,
            mode: LoadMode::Full,
            raw_version: None,
            ops_version: VersionRef::new("1"),
            rows: 1,
            files: Vec::new(),
            duplicates: Vec::new(),
            missing_columns: vec![("a.xlsx".to_owned(), vec!["b".to_owned(), "c".to_owned()])],
            no_match: Some("no files match `x`".to_owned()),
            renumbered: Vec::new(),
            held: Vec::new(),
            passed: Vec::new(),
            notices: vec!["a notice".to_owned()],
            unread_sheets: vec![("2026/a.xlsx".to_owned(), "Feb".to_owned())],
        }
    }

    #[test]
    fn mg_req_0462_5_a_sheet_that_nothing_reads_is_told() {
        let told = |others: &[Source]| {
            let own = source("books", "data/./books", "Ene");
            let table = declared_tables(&own).remove(0);
            let sources = [std::slice::from_ref(&own), others].concat();
            lines((Path::new("/p"), &sources), (&own, &table), &outcome())
        };
        let others = [
            "no files match `x`",
            "a notice",
            "a.xlsx: has no column `b`, `c`; its rows hold NULL there",
        ];
        let unread = "2026/a.xlsx: sheet `Feb` holds a table that nothing reads; to add it to \
                      `t`, set `sheet = [\"Ene\",\"Feb\"]`";
        let every = [&others[..], &[unread]].concat();
        assert_eq!(told(&[]), every);
        // Another location, or another sheet, reads it no more.
        assert_eq!(told(&[source("other", "data/other", "Feb")]), every);
        assert_eq!(told(&[source("other", "data", "Mar")]), every);
        assert_eq!(
            told(&[source("other", "data/x/../books/2026", "F*")]),
            others
        );
    }
}
