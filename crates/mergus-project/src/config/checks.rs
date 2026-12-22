//! The deprecated lists of `checks` of a folder `mergus.toml` (MG-REQ-0806.6): what each holds
//! and where it is written, for its warning and its rewriting as tables.

use std::ops::Range;

use serde_json::Value;

use super::convert::{self, Converted, Segment};

/// The option written as a list.
const CHECKS: &str = "checks";

/// The table of the tests that warn.
const WARNINGS: &str = "warnings";

/// How the section of a list is written, which says where its tables go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Under its header `[<model>]`: the byte after the last value of that part.
    Header(usize),
    /// Between braces: `<model> = { ... }`.
    Inline,
    /// With dotted keys: `<model>.checks = [...]`.
    Dotted,
}

/// One `checks` written as a list of texts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckList {
    /// The path of the file, as given.
    pub path: String,
    /// The line of the list, from 1.
    pub line: usize,
    /// The model, or `all`.
    pub model: String,
    /// How its section is written.
    pub section: Section,
    /// The entries, as written.
    pub entries: Vec<String>,
    /// The bytes of each entry, quotes included.
    pub entry_spans: Vec<Range<usize>>,
    /// The bytes of the list, brackets included.
    pub span: Range<usize>,
    /// Whether the section has `warnings` too.
    pub has_warnings: bool,
}

/// Every deprecated list of `checks` of `text`, the folder file `path`, in the order it writes
/// them; none when `text` is not TOML 1.0.
#[must_use]
pub fn check_lists(path: &str, text: &str) -> Vec<CheckList> {
    let Some(file) = convert::convert(path, text, &mut Vec::new()) else {
        return Vec::new();
    };
    let sections = file.value.as_object().into_iter().flatten();
    let mut found: Vec<CheckList> = sections
        .filter_map(|(model, section)| list(path, text, &file, model, section))
        .collect();
    found.sort_by_key(|list| list.span.start);
    found
}

/// The list of `checks` of the section `model` of `file`, whose text is `text`.
fn list(
    path: &str,
    text: &str,
    file: &Converted,
    model: &str,
    section: &Value,
) -> Option<CheckList> {
    let checks = section.get(CHECKS).filter(|checks| checks.is_array())?;
    let at = |key: &str| vec![Segment::Key(model.to_owned()), Segment::Key(key.to_owned())];
    let written = file.lines.get(&at(CHECKS))?;
    let mut entries = Vec::new();
    let mut entry_spans = Vec::new();
    for (index, entry) in checks.as_array()?.iter().enumerate() {
        let mut at = at(CHECKS);
        at.push(Segment::Index(index));
        entries.push(entry.as_str()?.to_owned());
        entry_spans.push(file.lines.get(&at)?.span.clone());
    }
    let header = file.lines.get(&at(CHECKS)[..1])?.span.clone();
    let section = match text.get(header.start..)?.chars().next() {
        Some('[') => Section::Header(end(text, file, model, written.span.end)),
        Some('{') => Section::Inline,
        _ => Section::Dotted,
    };
    Some(CheckList {
        path: path.to_owned(),
        line: written.value,
        model: model.to_owned(),
        section,
        entries,
        entry_spans,
        span: written.span.clone(),
        has_warnings: file.lines.contains_key(&at(WARNINGS)),
    })
}

/// The end of the last value written under the header of `model`, from `least`: a table with
/// a header of its own, such as `[<model>.pii]`, starts another part.
fn end(text: &str, file: &Converted, model: &str, least: usize) -> usize {
    let next = file
        .lines
        .iter()
        .filter(|(at, lines)| is_header(text, file, at, lines.span.start))
        .map(|(_, lines)| lines.span.start)
        .filter(|start| *start > least)
        .min()
        .unwrap_or(text.len());
    file.lines
        .iter()
        .filter(|(at, _)| at.len() > 1 && at.first() == Some(&Segment::Key(model.to_owned())))
        .map(|(_, lines)| lines.span.end)
        .filter(|end| *end <= next)
        .fold(least, usize::max)
}

/// Whether the value at `at`, whose bytes start at `start`, is a table with a header.
fn is_header(text: &str, file: &Converted, at: &[Segment], start: usize) -> bool {
    let value = at
        .iter()
        .try_fold(&file.value, |value, segment| match segment {
            Segment::Key(key) => value.get(key),
            Segment::Index(index) => value.get(index),
        });
    value.is_some_and(Value::is_object)
        && text.get(start..).is_some_and(|rest| rest.starts_with('['))
}
