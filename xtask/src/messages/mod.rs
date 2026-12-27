//! The `messages` check: every text for a person comes from the message files of `locales/`,
//! which say the same in each language (MG-REQ-1318).
//!
//! `cargo xtask messages` fails on what MG-REQ-1318.5 lists; `cargo xtask messages-generate`
//! writes `locales/en/schema.ftl`, which is never edited by hand (MG-REQ-1318.1).

mod catalog;
mod fluent;
mod schema;
mod uses;

use std::collections::BTreeSet;
use std::path::Path;

use crate::failure::Failure;
use fluent::Messages;

/// The folder of the message files.
const LOCALES: &str = "locales";

/// The language every key exists in first.
const SOURCE: &str = "en";

/// The other languages.
const TRANSLATIONS: [&str; 1] = ["es"];

/// The file of the descriptions of the schemas, whose keys no code has to use.
const SCHEMA: &str = "schema.ftl";

/// The `messages` check.
///
/// # Errors
///
/// Fails with one line per problem, or if a file cannot be read.
pub(crate) fn check(root: &Path) -> Result<(), Failure> {
    Failure::from_problems("messages", &problems(root)?)
}

/// Writes `locales/en/schema.ftl` from the descriptions of the schemas.
///
/// # Errors
///
/// Fails if a schema cannot be read, two properties have one key or the file cannot be written.
pub(crate) fn generate(root: &Path) -> Result<(), Failure> {
    let path = root.join(LOCALES).join(SOURCE).join(SCHEMA);
    std::fs::write(&path, schema::file(root)?).map_err(|error| Failure::io(&path, &error))
}

/// What is wrong with the messages of the repository at `root`, sorted.
fn problems(root: &Path) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    let source = Messages::read(root, SOURCE, &mut problems)?;
    for language in TRANSLATIONS {
        let translation = Messages::read(root, language, &mut problems)?;
        differences(&source, &translation, &mut problems);
    }
    used(&source, &uses::of(root, &source.parts)?, &mut problems);
    schema::outdated(root, &mut problems)?;
    catalog::differences(root, &mut problems)?;
    problems.sort();
    Ok(problems)
}

/// The keys that one language has and the other lacks, and those whose variables differ.
fn differences(source: &Messages, translation: &Messages, problems: &mut Vec<String>) {
    for (key, message) in &source.by_key {
        let Some(translated) = translation.by_key.get(key) else {
            let language = translation.language;
            problems.push(format!("{}: `{key}` is not in `{language}`", message.path));
            continue;
        };
        if message.variables != translated.variables {
            problems.push(format!(
                "{}: `{key}` has the variables {}, and {} in `{}`",
                translated.path,
                listed(&translated.variables),
                listed(&message.variables),
                source.language
            ));
        }
    }
    for (key, message) in &translation.by_key {
        if !source.by_key.contains_key(key) {
            let language = source.language;
            problems.push(format!("{}: `{key}` is not in `{language}`", message.path));
        }
    }
}

/// The names of `variables`, for a person.
fn listed(variables: &BTreeSet<String>) -> String {
    let names: Vec<String> = variables.iter().map(|name| format!("`${name}`")).collect();
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(", ")
    }
}

/// The keys that the code asks for and `source` lacks, and those of `source` that neither the
/// code nor a message that is used names.
fn used(source: &Messages, uses: &uses::Uses, problems: &mut Vec<String>) {
    for (key, path) in &uses.asked {
        if !source.by_key.contains_key(key) {
            let language = source.language;
            problems.push(format!("{path}: `{key}` is not in `{language}`"));
        }
    }
    let mut used: BTreeSet<&str> = BTreeSet::new();
    let mut left = uses.named(source.by_key.keys());
    while let Some(key) = left.pop() {
        if let Some(message) = source.by_key.get(key)
            && used.insert(key)
        {
            left.extend(message.refers.iter().map(String::as_str));
        }
    }
    for (key, message) in &source.by_key {
        let generated = message.path.ends_with(SCHEMA);
        if !generated && !fluent::is_term(key) && !used.contains(key.as_str()) {
            problems.push(format!("{}: `{key}` is unused", message.path));
        }
    }
}

#[cfg(test)]
mod tests;
