//! The parts of the messages of [`super::ProjectError`].

use mergus_contracts::{Text, text};

/// Formats the models of a cycle, back to the first.
pub(super) fn cycle_names(models: &[String]) -> String {
    models
        .iter()
        .chain(models.first())
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(" -> ")
}

/// Formats each reference of a cycle with the model it reads.
pub(super) fn cycle_references(models: &[String], references: &[(String, usize)]) -> Vec<Text> {
    let next = models.iter().skip(1).chain(models.first());
    references
        .iter()
        .zip(next)
        .map(|((path, line), name)| text!("project-reads", path, line, name))
        .collect()
}
