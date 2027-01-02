//! What a declaration that exists would change for what is known now (MG-REQ-0609.5). Only the lines
//! that change are written again: the comments, the order and the extensions of others stay.

use mergus_contracts::{Text, text};
use mergus_project::Declaration;
use mergus_project::yaml::{Entry, Node, Written, read};

use super::super::same;
use super::{Draft, DraftColumn, input_text, type_text};

/// A declaration with the lines that changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::declaring) struct Amended {
    /// The whole text.
    pub(in crate::declaring) text: String,
    /// The lines that change, in order; none when it says all that is known.
    pub(in crate::declaring) lines: Vec<AmendedLine>,
    /// What it says and the table no longer has, which a person decides.
    pub(in crate::declaring) left: Vec<Text>,
}

/// One line that changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmendedLine {
    /// The line in the new text, from 1.
    pub line: usize,
    /// What it said; `None` for a new line.
    pub before: Option<String>,
    /// What it says.
    pub after: String,
}

impl Draft {
    /// The declaration `current`, whose text is `written`, with what this draft knows and it does not
    /// say: a new column, a column whose values no longer fit in the declared type, and a new table
    /// that its code reads.
    ///
    /// # Errors
    ///
    /// Fails with the first change that cannot be written without changing the rest.
    pub(in crate::declaring) fn amended(
        &self,
        current: &Declaration,
        written: &str,
    ) -> Result<Amended, Text> {
        let mut text = Edited::of(written);
        let mut left = Vec::new();
        for input in &self.inputs {
            if !current.inputs.iter().any(|it| same(&it.local, &input.0)) {
                add(&mut text, "inputs", &input_text(input)).map_err(|it| it.of(current))?;
            }
        }
        for column in &self.columns {
            let own = current
                .columns
                .iter()
                .find(|it| same(&it.name, &column.name));
            match own {
                None => add(&mut text, "columns", &column.text()),
                Some(own) if !column.data_type.fits(&own.data_type) => {
                    retype(&mut text, &own.name, column)
                }
                Some(own) => {
                    if column.personal && own.personal_data.is_none() {
                        let (table, name) = (&current.name, &own.name);
                        left.push(text!("upkeep-draft-personal-loaded", table, column = name));
                    }
                    Ok(())
                }
            }
            .map_err(|it| it.of(current))?;
        }
        let gone = current
            .code_columns()
            .filter(|own| !self.columns.iter().any(|it| same(&it.name, &own.name)));
        let gone = gone.map(|own| {
            let (table, line) = (&current.name, own.line);
            text!("upkeep-draft-gone", table, column = &own.name, line)
        });
        left.extend(gone);
        Ok(Amended {
            lines: text.lines(written),
            text: text.text,
            left,
        })
    }
}

/// A text that changes, one line or one place at a time.
struct Edited {
    text: String,
    /// The line of the first text, from 0, that each line comes from; `None` for a new one.
    from: Vec<Option<usize>>,
}

impl Edited {
    fn of(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            from: (0..text.lines().count()).map(Some).collect(),
        }
    }

    /// Makes it `changed`, in which a line says something else or lines were added in one place.
    fn set(&mut self, changed: String) {
        let added = changed.lines().count().saturating_sub(self.from.len());
        let pairs = self.text.lines().zip(changed.lines());
        let at = pairs.take_while(|(old, new)| old == new).count();
        self.from.splice(at..at, vec![None; added]);
        self.text = changed;
    }

    /// The lines that the first text, `before`, has not.
    fn lines(&self, before: &str) -> Vec<AmendedLine> {
        let old: Vec<&str> = before.lines().collect();
        let all = self.text.lines().zip(&self.from).enumerate();
        let all = all.map(|(at, (after, from))| AmendedLine {
            line: at + 1,
            before: from
                .and_then(|from| old.get(from))
                .map(|it| (*it).to_owned()),
            after: after.to_owned(),
        });
        all.filter(|it| it.before.as_ref() != Some(&it.after))
            .collect()
    }
}

/// Where a change does not fit, and what it was.
struct Refused {
    line: usize,
    written: String,
}

impl Refused {
    fn of(self, declaration: &Declaration) -> Text {
        let Self { line, written } = self;
        text!(
            "upkeep-draft-not-written",
            path = &declaration.path,
            line,
            written
        )
    }
}

/// Adds `entry`, written `<name>: <value>`, at the end of the mapping `section` of `text`.
fn add(edited: &mut Edited, section: &str, entry: &str) -> Result<(), Refused> {
    let text = &edited.text;
    let refused = |line| Refused {
        line,
        written: format!("{section}: {entry}"),
    };
    let document = read(text.as_bytes()).map_err(|unread| refused(unread.line))?;
    let new = read(entry.as_bytes()).map_err(|unread| refused(unread.line))?;
    let mut wanted = document.clone();
    let end = newline(text);
    let (line, tried) = match document.get(section) {
        Some(node) => {
            let line = node.entries().last().map_or(node.line, |last| last.line);
            if let Some(own) = entry_of(&mut wanted, section) {
                own.value = joined(&own.value, &new);
            }
            (line, places(text, node, entry, end))
        }
        None => {
            // Before the columns, which every declaration has.
            let columns = document.entries().iter().position(|it| it.key == "columns");
            let at = columns.unwrap_or_default();
            let line = document.entries().get(at).map_or(1, |it| it.line);
            if let Written::Map(entries) = &mut wanted.written {
                let added = Entry {
                    key: section.to_owned(),
                    line,
                    value: new,
                };
                entries.insert(at, added);
            }
            let added = format!("{section}:{end}  {entry}{end}");
            (line, vec![(before_line(text, line), added)])
        }
    };
    let wanted = wanted.on_one_line();
    for (at, added) in tried {
        let mut changed = text.clone();
        changed.insert_str(at, &added);
        if is(&changed, &wanted) {
            edited.set(changed);
            return Ok(());
        }
    }
    Err(refused(line))
}

/// Each place of `text` where `entry` can be added to the mapping `node`, as a line of its own or
/// inside its `{ }`, with what to write there.
fn places(text: &str, node: &Node, entry: &str, end: &str) -> Vec<(usize, String)> {
    let Some(last) = node.entries().last() else {
        let from = before_line(text, node.line);
        return braces(text, from)
            .map(|at| (at, entry.to_owned()))
            .collect();
    };
    let from = before_line(text, last.line);
    let indent: String = text[from..].chars().take_while(|it| *it == ' ').collect();
    let lines = text.lines().count();
    let mut found = Vec::new();
    // A value of more than one line ends after the line that it begins on.
    for line in last.line..=lines {
        let at = before_line(text, line + 1);
        let before = match text[..at].ends_with('\n') {
            true => "",
            false => end,
        };
        found.push((at, format!("{before}{indent}{entry}{end}")));
    }
    for at in braces(text, from) {
        found.push((at, format!(", {entry}")));
        found.push((at, format!("{entry} ")));
    }
    found
}

/// The place of each `}` of `text` from `from` on.
fn braces(text: &str, from: usize) -> impl Iterator<Item = usize> {
    let braces = text[from..].match_indices('}');
    braces.map(move |(at, _)| from + at)
}

/// The type of the column `name` of `text`, changed to that of `column`.
fn retype(edited: &mut Edited, name: &str, column: &DraftColumn) -> Result<(), Refused> {
    let text = &edited.text;
    let new = type_text(&column.data_type);
    let refused = |line| Refused {
        line,
        written: format!("{name}: {new}"),
    };
    let document = read(text.as_bytes()).map_err(|unread| refused(unread.line))?;
    let mut wanted = document.clone();
    let value = entry_of(&mut wanted, "columns").and_then(|columns| {
        let Written::Map(columns) = &mut columns.value.written else {
            return None;
        };
        let own = columns.iter_mut().find(|it| it.key == name)?;
        match own.value.get("type").is_some() {
            true => Some(&mut entry_of(&mut own.value, "type")?.value),
            false => Some(&mut own.value),
        }
    });
    let Some(value) = value else {
        return Err(refused(1));
    };
    let line = value.line;
    let old = value
        .text()
        .map(str::to_owned)
        .unwrap_or_else(|| value.on_one_line());
    *value = read(new.as_bytes()).map_err(|unread| refused(unread.line))?;
    let wanted = wanted.on_one_line();
    let from = before_line(text, line);
    // With the quote that the value has on each side, if any, or without it.
    for quoted in [1, 0] {
        for (at, _) in text[from..].match_indices(old.as_str()) {
            let begin = (from + at).saturating_sub(quoted);
            let end = from + at + old.len() + quoted;
            if text.get(begin..end).is_none() {
                continue;
            }
            let mut changed = text.clone();
            changed.replace_range(begin..end, &new);
            if is(&changed, &wanted) {
                edited.set(changed);
                return Ok(());
            }
        }
    }
    Err(refused(line))
}

/// Whether `text` says `wanted`, the whole document on one line.
fn is(text: &str, wanted: &str) -> bool {
    read(text.as_bytes()).is_ok_and(|document| document.on_one_line() == wanted)
}

/// The entry `key` of the mapping `node`.
fn entry_of<'n>(node: &'n mut Node, key: &str) -> Option<&'n mut Entry> {
    match &mut node.written {
        Written::Map(entries) => entries.iter_mut().find(|entry| entry.key == key),
        _ => None,
    }
}

/// The mapping `node` followed by the entries of `more`.
fn joined(node: &Node, more: &Node) -> Node {
    let entries = node.entries().iter().chain(more.entries());
    Node {
        line: node.line,
        written: Written::Map(entries.cloned().collect()),
    }
}

/// The place where the line `line` of `text` begins, from 1, or where the text ends.
fn before_line(text: &str, line: usize) -> usize {
    let lines = text.split_inclusive('\n').take(line.saturating_sub(1));
    lines.map(str::len).sum()
}

/// How the lines of `text` end.
fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}
