//! `checks` in its deprecated form, a list of texts: the warning of each list, which shows the
//! tables that replace it, and the rewriting of `mergus migrate --project` (MG-REQ-0806.6).

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use crate::{CheckContext, Rewritten, TestTables, rewrite_checks};
use mergus_ports::{FileSystem, PortError, SqlParser};
use mergus_project::{CheckList, ConfigKind, Section, check_lists, read_layout};

use super::secret_reference::TextFile;
use crate::commands::diagnostic::{Diagnostic, Location};
use crate::commands::error::CliError;

/// The code of the warning of a list of `checks` (MG-REQ-0806.6).
const DEPRECATED: &str = "MG-0807";

/// The tables of a list this command cannot show, since an entry of it is not valid.
const EXAMPLE: &str = "`[<model>.checks]` with keys such as `not_null = [\"<column>\"]`";

/// What the rewriting of a list comes to.
enum Outcome {
    /// It can be written as these tables.
    Tables(TestTables),
    /// It stays as it is, for this reason.
    Left(String),
}

/// The names of the models of the project at `root`; none when its layout is not valid, which
/// the command itself reports.
pub(super) fn models(files: &dyn FileSystem, root: &Path) -> BTreeSet<String> {
    read_layout(files, root).map_or_else(
        |_| BTreeSet::new(),
        |layout| layout.models.into_iter().map(|model| model.name).collect(),
    )
}

/// The lists of `file`, in the order it writes them: only a folder file has them.
fn lists(file: &TextFile) -> Vec<CheckList> {
    if file.kind == ConfigKind::Folder {
        check_lists(&file.path, &file.text)
    } else {
        Vec::new()
    }
}

/// The warning of each list of `file`, located at its line. A parser that cannot be reached is
/// reported by the command itself.
pub(super) fn warnings(
    file: &TextFile,
    parser: &dyn SqlParser,
    models: &BTreeSet<String>,
) -> Vec<Diagnostic> {
    lists(file)
        .iter()
        .map(|list| match outcome(list, parser, models) {
            Ok(Outcome::Tables(tables)) => {
                let shown = shown(list, &tables);
                let hint = format!(
                    "Run `{} migrate {}`, which writes them.",
                    crate::commands::name::PRODUCT,
                    crate::commands::table::FILES
                );
                warning(list, &format!("write {shown}"), hint)
            }
            Ok(Outcome::Left(reason)) => left(list, &reason),
            Err(_) => left(list, "it could not be read"),
        })
        .collect()
}

/// Writes each list of `file` as tables, and returns whether it changed one, with the warning
/// of each list that stays as it is.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the parser cannot be reached.
pub(super) fn rewritten(
    file: &mut TextFile,
    parser: &dyn SqlParser,
    models: &BTreeSet<String>,
) -> Result<(bool, Vec<Diagnostic>), CliError> {
    let mut changed = false;
    let mut kept = Vec::new();
    // From the last one, so that the bytes of the others stay where they are.
    for list in lists(file).iter().rev() {
        let outcome = outcome(list, parser, models)
            .map_err(|error| CliError::Unreadable(error.to_string()))?;
        match outcome {
            Outcome::Tables(tables) => {
                write(&mut file.text, list, &tables);
                changed = true;
            }
            Outcome::Left(reason) => kept.push(left(list, &reason)),
        }
    }
    kept.reverse();
    Ok((changed, kept))
}

/// What the rewriting of `list` comes to.
fn outcome(
    list: &CheckList,
    parser: &dyn SqlParser,
    models: &BTreeSet<String>,
) -> Result<Outcome, PortError> {
    let entries: Vec<&str> = list.entries.iter().map(String::as_str).collect();
    let found = rewrite_checks(&entries, &CheckContext { parser, models })?;
    Ok(match found {
        Rewritten::Tables(tables) if list.has_warnings && !tables.warnings.is_empty() => {
            Outcome::Left(format!(
                "`{}.warnings` is a table already: move the `warn` entries of the list to it",
                list.model
            ))
        }
        Rewritten::Tables(tables) => Outcome::Tables(tables),
        Rewritten::Refused(entries) => Outcome::Left(format!(
            "a table cannot hold these entries together: `{}`",
            entries.join("`, `")
        )),
        Rewritten::Invalid => {
            Outcome::Left(format!("an entry of it is not valid; write {EXAMPLE}"))
        }
    })
}

/// The tables of `list`, on one line, as the warning shows them.
fn shown(list: &CheckList, tables: &TestTables) -> String {
    let shown: Vec<String> = named(tables)
        .map(|(name, lines)| {
            let keys = joined(lines, "; ");
            format!("`[{}.{name}]` with `{keys}`", list.model)
        })
        .collect();
    if shown.is_empty() {
        return format!(
            "`[{}.checks]`, or nothing, since the list is empty",
            list.model
        );
    }
    shown.join(" and ")
}

/// `lines`, the lines of a table, on one line with `separator` between two keys: the items a
/// list has on lines of their own go next to each other.
fn joined(lines: &[String], separator: &str) -> String {
    let mut text = String::new();
    for line in lines {
        if line == "]" {
            if text.ends_with(',') {
                text.pop();
            }
        } else if text.ends_with(',') {
            text.push(' ');
        } else if !text.is_empty() && !text.ends_with('[') {
            text.push_str(separator);
        }
        text.push_str(line.trim());
    }
    text
}

/// The tables that hold a test, by name.
fn named(tables: &TestTables) -> impl Iterator<Item = (&'static str, &Vec<String>)> {
    [("checks", &tables.checks), ("warnings", &tables.warnings)]
        .into_iter()
        .filter(|(_, lines)| !lines.is_empty())
}

/// The warning of `list`, which ends with `form`, with `hint`.
fn warning(list: &CheckList, form: &str, hint: String) -> Diagnostic {
    Diagnostic {
        location: Some(Location {
            file: list.path.clone(),
            line: Some(list.line),
            column: None,
        }),
        hint: Some(hint),
        ..Diagnostic::warning_of_code(
            DEPRECATED,
            format!(
                "`{}` line {}: key `{}.checks` is a list of texts, a deprecated form; {form}",
                list.path, list.line, list.model
            ),
        )
    }
}

/// The warning of `list`, which stays as it is for `reason`.
fn left(list: &CheckList, reason: &str) -> Diagnostic {
    let hint = format!(
        "`{} migrate {}` leaves this list as it is; change it by hand.",
        crate::commands::name::PRODUCT,
        crate::commands::table::FILES
    );
    warning(list, reason, hint)
}

/// Replaces `list` in `text`, the text of its file, by `tables`. The comments inside the list
/// and after it go with the tables; every other byte stays.
fn write(text: &mut String, list: &CheckList, tables: &TestTables) {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    match list.section {
        Section::Header(end) => write_headers(text, list, tables, end, newline),
        Section::Inline | Section::Dotted => write_inline(text, list, tables, newline),
    }
}

/// Replaces the line of `list` by the parts `[<model>.checks]` and `[<model>.warnings]`, after
/// the last value of its section, which ends at `end`.
fn write_headers(
    text: &mut String,
    list: &CheckList,
    tables: &TestTables,
    end: usize,
    newline: &str,
) {
    let line = line_of(text, &list.span);
    let mut added = String::new();
    let mut comments = comments(text, list, line.end);
    let mut named: Vec<(&str, &[String])> = named(tables)
        .map(|(name, lines)| (name, lines.as_slice()))
        .collect();
    if named.is_empty() && !comments.is_empty() {
        named.push(("checks", &[]));
    }
    for (name, lines) in named {
        let header = [format!("[{}.{name}]", list.model)];
        let comments = std::mem::take(&mut comments);
        added.push_str(newline);
        for line in header.iter().chain(&comments).chain(lines) {
            added.push_str(line);
            added.push_str(newline);
        }
    }
    let at = end_of_line(text, end);
    // A file that ends without a line break ends one here, unless its last line goes.
    if !text[..at].ends_with('\n') && at != line.end && !added.is_empty() {
        added.insert_str(0, newline);
    }
    text.insert_str(at, &added);
    text.replace_range(line, "");
}

/// Replaces `list` by inline tables, where no header can go.
fn write_inline(text: &mut String, list: &CheckList, tables: &TestTables, newline: &str) {
    let mut added = inline(&tables.checks);
    if !tables.warnings.is_empty() {
        let warnings = inline(&tables.warnings);
        if list.section == Section::Inline {
            added.push_str(&format!(", warnings = {warnings}"));
        } else {
            let key = key_before(text, list.span.start);
            let at = content_end(text, list.span.end);
            text.insert_str(at, &format!("{newline}{key}warnings = {warnings}"));
        }
    }
    // A line of an inline table holds no comment, so those of the list go above it.
    let comments = comments(text, list, list.span.end);
    text.replace_range(list.span.clone(), &added);
    let start = text[..list.span.start].rfind('\n').map_or(0, |at| at + 1);
    let above: String = comments
        .iter()
        .map(|line| format!("{line}{newline}"))
        .collect();
    text.insert_str(start, &above);
}

/// `lines`, the lines of a table, as an inline table.
fn inline(lines: &[String]) -> String {
    if lines.is_empty() {
        return "{}".to_owned();
    }
    format!("{{ {} }}", joined(lines, ", "))
}

/// The whole lines the key and the value at `span` take, with the end of the last one.
fn line_of(text: &str, span: &Range<usize>) -> Range<usize> {
    let start = text[..span.start].rfind('\n').map_or(0, |at| at + 1);
    start..end_of_line(text, span.end)
}

/// The byte after the end of the line of the byte `at`.
fn end_of_line(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |end| at + end + 1)
}

/// The byte where the content of the line of the byte `at` ends, before its line break.
fn content_end(text: &str, at: usize) -> usize {
    let rest = &text[at..];
    let line = rest.split('\n').next().unwrap_or_default();
    at + line.trim_end_matches('\r').len()
}

/// The comments of `list` in `text`, between its entries and after it up to `end`, one per
/// line.
fn comments(text: &str, list: &CheckList, end: usize) -> Vec<String> {
    let starts = std::iter::once(list.span.start).chain(list.entry_spans.iter().map(|e| e.end));
    let ends = list
        .entry_spans
        .iter()
        .map(|e| e.start)
        .chain(std::iter::once(end));
    let gaps = starts
        .zip(ends)
        .filter_map(|(start, end)| text.get(start..end));
    gaps.flat_map(str::lines)
        .filter_map(|line| line.find('#').map(|at| line[at..].trim_end().to_owned()))
        .collect()
}

/// The text of the dotted key whose value starts at `at`, without its last part `checks`: the
/// prefix of the key of another option of the same section.
fn key_before(text: &str, at: usize) -> String {
    let line = text[..at].rsplit('\n').next().unwrap_or_default();
    line.rfind("checks").map_or_else(String::new, |key| {
        line[..key].trim_end_matches(['"', '\'']).to_owned()
    })
}
