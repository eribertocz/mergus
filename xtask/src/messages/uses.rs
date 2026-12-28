//! The keys that the code names (MG-REQ-1318.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use crate::failure::Failure;
use crate::workspace;

/// The calls of the Rust code whose first argument is a key.
const RUST: [&str; 5] = [
    "text!(",
    "message!(",
    "Text::new(",
    "Message::new(",
    "Reason::new(",
];

/// The call of the interface whose first argument is a key.
const UI: [&str; 1] = ["text("];

/// The folders of the code of the interface: its pages, what writes their manifest, and the
/// example sections, which show their texts as a real one does.
const INTERFACE: [&str; 3] = ["ui/src", "ui/scripts", "ui/tests/pieces"];

/// The keys the code names, outside its tests.
#[derive(Default)]
pub(super) struct Uses {
    /// Every literal with the shape of a key: one may reach a call through a `match` or a table.
    pub(super) written: BTreeSet<String>,
    /// The keys a call asks for, each with the path of the first file that does.
    pub(super) asked: BTreeMap<String, String>,
    /// What surrounds the part of a key that the interface computes, as in
    /// `` text(`permission-${name}-more`) ``.
    computed: Vec<(String, String)>,
}

impl Uses {
    /// The keys among `known` that the code names or computes.
    pub(super) fn named<'k>(&self, known: impl Iterator<Item = &'k String>) -> Vec<&'k str> {
        let computed = |key: &str| {
            self.computed.iter().any(|(before, after)| {
                key.strip_prefix(before.as_str())
                    .is_some_and(|rest| rest.len() > after.len() && rest.ends_with(after.as_str()))
            })
        };
        known
            .filter(|key| {
                self.written.contains(*key) || self.asked.contains_key(*key) || computed(key)
            })
            .map(String::as_str)
            .collect()
    }
}

/// Reads the code of `crates/` and of the interface under `root`. A key of the crate that
/// writes it is asked for wherever it is: `parts` are the crates that have messages.
///
/// # Errors
///
/// Fails if a folder or a file cannot be read.
pub(super) fn of(root: &Path, parts: &BTreeSet<String>) -> Result<Uses, Failure> {
    let mut uses = Uses::default();
    for (path, calls) in sources(root)? {
        let shown = workspace::show(root, &path);
        let code = code(&workspace::read(&path)?);
        let own = part(&shown).filter(|own| parts.contains(*own));
        let mut asked: Vec<String> = literals(&code)
            .filter(|key| own.is_some_and(|own| is_of(key, own)))
            .collect();
        for call in calls {
            let first = code.split(call).skip(1).filter_map(literal);
            asked.extend(first.map(str::to_owned));
        }
        for key in asked {
            if let Some((before, rest)) = key.split_once("${") {
                let after = rest.split_once('}').map_or("", |(_, after)| after);
                uses.computed.push((before.to_owned(), after.to_owned()));
            } else {
                uses.asked.entry(key).or_insert_with(|| shown.clone());
            }
        }
        uses.written.extend(literals(&code));
    }
    Ok(uses)
}

/// The files of the code that is no test, each with the calls that take a key in it.
fn sources(root: &Path) -> Result<Vec<(PathBuf, &'static [&'static str])>, Failure> {
    let mut sources: Vec<(PathBuf, &'static [&'static str])> = Vec::new();
    for path in workspace::rust_files(&root.join("crates"))? {
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let folder = |name: &str| {
            let mut parts = relative.components();
            parts.any(|part| part == Component::Normal(name.as_ref()))
        };
        let of_tests = relative.file_stem().is_some_and(|stem| {
            stem == "tests" || stem.to_str().is_some_and(|stem| stem.ends_with("_tests"))
        });
        if folder("src") && !folder("tests") && !of_tests {
            sources.push((path, &RUST));
        }
    }
    for folder in INTERFACE {
        let folder = root.join(folder);
        if folder.is_dir() {
            typescript(&folder, &mut sources)?;
        }
    }
    Ok(sources)
}

/// The part of the messages of the crate that holds the file `path`.
fn part(path: &str) -> Option<&str> {
    let folder = path.strip_prefix("crates/")?.split('/').next()?;
    folder.strip_prefix("mergus-")
}

/// Whether `key` is one of `part`.
fn is_of(key: &str, part: &str) -> bool {
    let rest = key.strip_prefix(part);
    rest.is_some_and(|rest| rest.starts_with('-'))
}

/// Adds the TypeScript files under `dir` to `sources`, without those of the tests.
fn typescript(
    dir: &Path,
    sources: &mut Vec<(PathBuf, &'static [&'static str])>,
) -> Result<(), Failure> {
    for path in workspace::sorted_entries(dir)? {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            typescript(&path, sources)?;
        } else if name.ends_with(".ts") && !name.ends_with(".test.ts") {
            sources.push((path, &UI));
        }
    }
    Ok(())
}

/// `text` without its comment lines and its tests: what follows a line `#[cfg(test)]`, or only
/// the next line when it declares a module of another file.
fn code(text: &str) -> String {
    let mut code = String::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed == "#[cfg(test)]" {
            let attribute = |line: &&str| line.trim().starts_with("#[");
            while lines.next_if(attribute).is_some() {}
            match lines.next() {
                Some(next) if next.trim_end().ends_with(';') => continue,
                _ => break,
            }
        }
        if !trimmed.starts_with("//") {
            code.push_str(line);
            code.push('\n');
        }
    }
    code
}

/// Every literal of `code` with the shape of a key.
fn literals(code: &str) -> impl Iterator<Item = String> + '_ {
    let quotes = |character| matches!(character, '"' | '\'' | '`');
    code.split(quotes)
        .filter(|part| is_key(part))
        .map(str::to_owned)
}

/// The literal `code` starts with, after blanks; a template of the interface too.
fn literal(code: &str) -> Option<&str> {
    let code = code.trim_start();
    let quote = code
        .chars()
        .next()
        .filter(|first| "\"'`".contains(*first))?;
    code.get(1..)?.split(quote).next()
}

/// Whether `text` has the shape of a key: words of lower case letters and digits joined by `-`.
fn is_key(text: &str) -> bool {
    let word = |word: &str| {
        !word.is_empty()
            && word
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    text.contains('-') && text.split('-').all(word)
}
