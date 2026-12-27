//! The messages of the files of one language.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use fluent_syntax::parser;

use super::LOCALES;
use crate::failure::Failure;
use crate::workspace;

/// What the check needs of one message or term.
#[derive(Default)]
pub(super) struct Message {
    /// The path of its file, relative to the root.
    pub(super) path: String,
    /// The variables of its value.
    pub(super) variables: BTreeSet<String>,
    /// The messages and terms its value shows.
    pub(super) refers: BTreeSet<String>,
}

/// The messages of one language by their keys; the key of a term starts with `-`.
pub(super) struct Messages {
    /// The language, `en` or `es`.
    pub(super) language: &'static str,
    /// The messages and the terms.
    pub(super) by_key: BTreeMap<String, Message>,
    /// The names of the files, without `.ftl`.
    pub(super) parts: BTreeSet<String>,
}

/// Whether `key` is that of a term, which no code can ask for.
pub(super) fn is_term(key: &str) -> bool {
    key.starts_with('-')
}

impl Messages {
    /// Reads every file of `language` under `root`; what does not parse, and a key that two
    /// messages have, is one of `problems`.
    ///
    /// # Errors
    ///
    /// Fails if a file cannot be read.
    pub(super) fn read(
        root: &Path,
        language: &'static str,
        problems: &mut Vec<String>,
    ) -> Result<Self, Failure> {
        let (mut by_key, mut parts) = (BTreeMap::new(), BTreeSet::new());
        for path in files(&root.join(LOCALES).join(language))? {
            let shown = workspace::show(root, &path);
            let text = workspace::read(&path)?;
            parts.extend(
                path.file_stem()
                    .and_then(|stem| Some(stem.to_str()?.to_owned())),
            );
            let resource = parser::parse(text.as_str()).unwrap_or_else(|(partial, errors)| {
                for error in errors {
                    let before = text.get(..error.pos.start).unwrap_or_default();
                    let line = before.lines().count().max(1);
                    problems.push(format!("{shown}: does not parse at line {line}: {error}"));
                }
                partial
            });
            for entry in &resource.body {
                let (key, value) = match entry {
                    Entry::Message(message) => (message.id.name.to_owned(), message.value.as_ref()),
                    Entry::Term(term) => (format!("-{}", term.id.name), Some(&term.value)),
                    _ => continue,
                };
                let mut message = Message {
                    path: shown.clone(),
                    ..Message::default()
                };
                let Some(value) = value else {
                    problems.push(format!("{shown}: `{key}` has no value"));
                    continue;
                };
                message.pattern(value);
                if by_key.insert(key.clone(), message).is_some() {
                    problems.push(format!("{shown}: `{key}` is written twice"));
                }
            }
        }
        Ok(Self {
            language,
            by_key,
            parts,
        })
    }
}

impl Message {
    /// Adds what `pattern` shows.
    fn pattern(&mut self, pattern: &Pattern<&str>) {
        for element in &pattern.elements {
            if let PatternElement::Placeable { expression } = element {
                self.expression(expression);
            }
        }
    }

    /// Adds what `expression` shows.
    fn expression(&mut self, expression: &Expression<&str>) {
        match expression {
            Expression::Inline(inline) => self.inline(inline),
            Expression::Select { selector, variants } => {
                self.inline(selector);
                for variant in variants {
                    self.pattern(&variant.value);
                }
            }
        }
    }

    /// Adds what `inline` shows.
    fn inline(&mut self, inline: &InlineExpression<&str>) {
        let arguments = match inline {
            InlineExpression::VariableReference { id } => {
                self.variables.insert(id.name.to_owned());
                None
            }
            InlineExpression::MessageReference { id, .. } => {
                self.refers.insert(id.name.to_owned());
                None
            }
            InlineExpression::TermReference { id, arguments, .. } => {
                self.refers.insert(format!("-{}", id.name));
                arguments.as_ref()
            }
            InlineExpression::FunctionReference { arguments, .. } => Some(arguments),
            InlineExpression::Placeable { expression } => {
                self.expression(expression);
                None
            }
            InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => None,
        };
        if let Some(arguments) = arguments {
            for argument in &arguments.positional {
                self.inline(argument);
            }
            for argument in &arguments.named {
                self.inline(&argument.value);
            }
        }
    }
}

/// The `.ftl` files under `dir`, at any depth.
fn files(dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let mut found = Vec::new();
    for path in workspace::sorted_entries(dir)? {
        if path.is_dir() {
            found.extend(files(&path)?);
        } else if path.extension().is_some_and(|extension| extension == "ftl") {
            found.push(path);
        }
    }
    Ok(found)
}
