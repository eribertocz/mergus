//! Column names DuckDB cannot tell apart are numbered (MG-REQ-0639): a later column whose
//! name equals an earlier one, letter case aside, is stored as `<name>_<n>`.

use std::collections::BTreeSet;

use mergus_contracts::{Text, Told, displayed, text};

use crate::{Engine, ModelStep, PlanModel};

/// A column of a step's output stored under a numbered name (MG-REQ-0639.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Numbered {
    /// The model.
    pub model: String,
    /// The step that outputs the column.
    pub step: String,
    /// The column's name, as the step gives it.
    pub name: String,
    /// The name it is stored as: `<name>_<n>`.
    pub stored: String,
    /// The first column of the output whose name equals `name`, letter case aside, as written.
    pub first: String,
}

impl Told for Numbered {
    fn text(&self) -> Text {
        text!(
            "plan-numbered",
            model = &self.model,
            step = &self.step,
            name = &self.name,
            stored = &self.stored,
            first = &self.first
        )
    }
}

displayed!(Numbered);

/// The stored name of each of `names`, the output columns of a step in their output order
/// (MG-REQ-0639): the first of the names equal letter case aside is kept as written, and
/// each later one is `<name>_<n>`, with the smallest `n` from 1 that no column of the output,
/// nor an earlier numbered name, holds, letter case aside. No other name changes, so the
/// stored names depend only on `names` and their order (MG-REQ-0639.3).
#[must_use]
pub fn stored_names<S: AsRef<str>>(names: &[S]) -> Vec<String> {
    number(names)
        .into_iter()
        .map(|(stored, _)| stored)
        .collect()
}

/// The columns of `names`, the output of the step `step` of `model`, that are stored under a
/// numbered name ([`stored_names`]), in their output order.
#[must_use]
pub fn renumbered<S: AsRef<str>>(model: &str, step: &str, names: &[S]) -> Vec<Numbered> {
    number(names)
        .into_iter()
        .zip(names)
        .filter_map(|((stored, first), name)| {
            first.map(|first| Numbered {
                model: model.to_owned(),
                step: step.to_owned(),
                name: name.as_ref().to_owned(),
                stored,
                first,
            })
        })
        .collect()
}

/// The numbered columns of every model of `models`, in their order, then in the order of
/// their steps and columns (MG-REQ-0639.1): of every DuckDB step, of every Polars step a
/// DuckDB step reads, and of the model's result, its last step. A Polars step read only by
/// Polars steps keeps its names.
#[must_use]
pub fn numbered(models: &[PlanModel]) -> Vec<Numbered> {
    models.iter().flat_map(numbered_of).collect()
}

/// The numbered columns of the steps of `model` that MG-REQ-0639.1 covers.
pub(crate) fn numbered_of(model: &PlanModel) -> Vec<Numbered> {
    let read_by_duckdb: BTreeSet<&str> = model
        .steps
        .iter()
        .filter(|step| step.engine == Engine::Duckdb)
        .flat_map(|step| step.reads.iter().map(|read| read.step.as_str()))
        .collect();
    let last = model.steps.len().saturating_sub(1);
    model
        .steps
        .iter()
        .enumerate()
        .filter(|(index, step)| {
            step.engine == Engine::Duckdb
                || *index == last
                || read_by_duckdb.contains(step.name.as_str())
        })
        .flat_map(|(_, step)| renumbered(&model.name, &step.name, &column_names(step)))
        .collect()
}

/// The names of the output columns of `step`, in their order.
fn column_names(step: &ModelStep) -> Vec<&str> {
    step.columns
        .iter()
        .map(|column| column.name.as_str())
        .collect()
}

/// The stored name of each of `names`, with the first name equal to it, letter case aside,
/// when it is numbered.
fn number<S: AsRef<str>>(names: &[S]) -> Vec<(String, Option<String>)> {
    let mut held: BTreeSet<String> = names.iter().map(|name| folded(name.as_ref())).collect();
    let mut seen: Vec<&str> = Vec::with_capacity(names.len());
    let mut stored = Vec::with_capacity(names.len());
    for name in names {
        let name = name.as_ref();
        let key = folded(name);
        match seen.iter().find(|earlier| folded(earlier) == key) {
            Some(first) => {
                let numbered = (1_u64..)
                    .map(|n| format!("{name}_{n}"))
                    .find(|candidate| !held.contains(&folded(candidate)))
                    .unwrap_or_default();
                held.insert(folded(&numbered));
                stored.push((numbered, Some((*first).to_owned())));
            }
            None => stored.push((name.to_owned(), None)),
        }
        seen.push(name);
    }
    stored
}

/// `name` with letter case aside, as DuckDB compares identifiers.
fn folded(name: &str) -> String {
    name.to_lowercase()
}
