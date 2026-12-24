//! The labels of every table, following lineage (MG-REQ-1035), and the gold gate
//! (MG-REQ-1036).

use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::{ColumnLineage, Gate, GateError, InputColumn, LineageEntry};
use mergus_project::Source;

use crate::{ModelPii, PiiDecisions, PiiEntry, PiiLabel};

/// The code of a gold column labelled `pii` without its model `allow` (MG-REQ-1036.1).
pub const GOLD_PII: &str = "MG-1010";

/// The labels of one table, raw or model output (MG-REQ-1035).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableLabels {
    /// The labels of each column its parse names, lowercase, as found.
    columns: BTreeMap<String, BTreeSet<PiiLabel>>,
    /// The labels every column of the table takes: those of every input column of a model
    /// that is not resolved (MG-REQ-1035.3).
    rest: BTreeSet<PiiLabel>,
    /// The output columns its parse names (MG-REQ-1035.7).
    names: BTreeSet<String>,
    /// The columns whose labels a `none` entry removes (MG-REQ-1035.4).
    cleared: BTreeSet<String>,
    /// The labelled names that another of its columns may have too, so that a later one is
    /// stored as `<name>_<n>` (MG-REQ-0639): the parse does not say which.
    repeated: BTreeMap<String, Repeated>,
    /// Whether its parse names every output column (MG-REQ-1035.7); a raw table is.
    resolved: bool,
    /// The part of its code that is not followed, in words, when it is not resolved and the
    /// parse can tell (MG-REQ-1036.2).
    unfollowed: Option<String>,
}

/// What a name that may be repeated gives the columns stored as `<name>_<n>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Repeated {
    /// Their labels.
    labels: BTreeSet<PiiLabel>,
    /// The columns whose labels a `none` entry of a model before removed (MG-REQ-1035.4).
    cleared: BTreeSet<String>,
}

impl TableLabels {
    /// The labels of `column`: `pii` alone when it holds both (MG-REQ-1035.1), none when a
    /// `none` entry removes them (MG-REQ-1035.4).
    #[must_use]
    pub fn of(&self, column: &str) -> BTreeSet<PiiLabel> {
        let column = column.to_lowercase();
        if self.cleared.contains(&column) {
            return BTreeSet::new();
        }
        let mut labels = self.rest.clone();
        labels.extend(self.columns.get(&column).into_iter().flatten().copied());
        labels.extend(self.numbered(&column));
        if labels.contains(&PiiLabel::Pii) {
            labels.remove(&PiiLabel::Pseudonymized);
        }
        labels
    }

    /// The labels of `column`, lowercase, as one stored under a numbered name.
    fn numbered(&self, column: &str) -> BTreeSet<PiiLabel> {
        let mut labels = BTreeSet::new();
        let mut name = column;
        while let Some((first, number)) = name.rsplit_once('_')
            && !number.is_empty()
            && number.chars().all(|digit| digit.is_ascii_digit())
        {
            let repeated = self.repeated.get(first);
            if let Some(repeated) = repeated.filter(|it| !it.cleared.contains(column)) {
                labels.extend(&repeated.labels);
            }
            name = first;
        }
        labels
    }

    /// Whether `column` may be a labelled column stored under a numbered name, which its parse
    /// does not name: only the real output columns say whether it exists.
    #[must_use]
    pub fn may_number(&self, column: &str) -> bool {
        let column = column.to_lowercase();
        !self.names.contains(&column) && !self.numbered(&column).is_empty()
    }

    /// The labelled columns its parse names, with their labels, by name.
    #[must_use]
    pub fn labelled(&self) -> BTreeMap<String, BTreeSet<PiiLabel>> {
        self.columns
            .keys()
            .map(|column| (column.clone(), self.of(column)))
            .filter(|(_, labels)| !labels.is_empty())
            .collect()
    }

    /// The output columns its parse names: an alias, a plain column reference, and each
    /// labelled input column that `*` passes (MG-REQ-1035.7).
    #[must_use]
    pub fn names(&self) -> &BTreeSet<String> {
        &self.names
    }

    /// Whether its parse names every output column (MG-REQ-1035.7).
    #[must_use]
    pub fn is_resolved(&self) -> bool {
        self.resolved
    }

    /// Adds the repeated names of `passed`, a table that a `*` passes whole.
    fn pass_repeated(&mut self, passed: &Self) {
        for (name, found) in &passed.repeated {
            let mut found = found.clone();
            found.cleared.extend(passed.cleared.iter().cloned());
            if let Some(earlier) = self.repeated.get(name) {
                // The same number may be a column of either table.
                found.labels.extend(&earlier.labels);
                found
                    .cleared
                    .retain(|column| earlier.cleared.contains(column));
            }
            self.repeated.insert(name.clone(), found);
        }
    }

    /// The labels of every column any column of the table may carry: what a model that is
    /// not resolved gives each of its output columns (MG-REQ-1035.3).
    fn every(&self) -> BTreeSet<PiiLabel> {
        let mut labels = self.rest.clone();
        for labelled in self.labelled().into_values() {
            labels.extend(labelled);
        }
        for repeated in self.repeated.values() {
            labels.extend(&repeated.labels);
        }
        labels
    }
}

/// One model, as the labels need it.
#[derive(Clone, Copy, Debug)]
pub struct LabelModel<'a> {
    /// The model name.
    pub name: &'a str,
    /// The tables it reads: a model bare, a raw table as `raw.<table>`, lowercase.
    pub inputs: &'a [String],
    /// Its column lineage; [`ColumnLineage::Opaque`] for a Python model.
    pub lineage: &'a ColumnLineage,
    /// The entries of its `pii` option.
    pub pii: &'a ModelPii,
    /// Its real output columns, once stage 5 computed them (MG-REQ-1035.7).
    pub columns: Option<&'a [String]>,
}

/// The labels of every raw table of `sources`, named `raw.<source>__<table>`, and of every
/// model of `models`, by name (MG-REQ-1035). A model is labelled after the models it reads.
#[must_use]
pub fn project_labels(
    sources: &[Source],
    models: &[LabelModel<'_>],
) -> BTreeMap<String, TableLabels> {
    let mut tables = raw_labels(sources);
    let names: BTreeSet<&str> = models.iter().map(|model| model.name).collect();
    let mut pending: Vec<&LabelModel<'_>> = models.iter().collect();
    while !pending.is_empty() {
        let before = pending.len();
        let mut later = Vec::new();
        for model in pending {
            let ready = model.inputs.iter().all(|input| {
                !names.contains(input.as_str()) || tables.contains_key(input) || input == model.name
            });
            if ready {
                let labels = model_labels(model, &tables);
                tables.insert(model.name.to_owned(), labels);
            } else {
                later.push(model);
            }
        }
        if later.len() == before {
            // A cycle cannot reach this point after stage 1 (MG-REQ-0375); label what is left
            // with what is known.
            for model in later {
                let labels = model_labels(model, &tables);
                tables.insert(model.name.to_owned(), labels);
            }
            break;
        }
        pending = later;
    }
    tables
}

/// The labels of every raw table of `sources`, named `raw.<source>__<table>`: the label of
/// each column's decision (MG-REQ-1031.3).
fn raw_labels(sources: &[Source]) -> BTreeMap<String, TableLabels> {
    let mut tables = BTreeMap::new();
    for source in sources {
        let decisions = PiiDecisions::of(source);
        for table in decisions.tables() {
            let mut labels = TableLabels {
                resolved: true,
                ..TableLabels::default()
            };
            for (column, decision) in decisions.table(table) {
                if let Some(label) = decision.label() {
                    let column = column.to_lowercase();
                    labels.names.insert(column.clone());
                    labels.columns.entry(column).or_default().insert(label);
                }
            }
            let name = format!("raw.{}__{table}", source.name).to_lowercase();
            tables.insert(name, labels);
        }
    }
    tables
}

/// The labels of `model`, from the labels of the tables it reads.
fn model_labels(model: &LabelModel<'_>, tables: &BTreeMap<String, TableLabels>) -> TableLabels {
    let empty = TableLabels::default();
    let input = |name: &str| tables.get(name).unwrap_or(&empty);
    let found = match model.lineage {
        ColumnLineage::Resolved(entries) => resolved(entries, &input),
        ColumnLineage::Opaque { part } => Err(part.map(str::to_owned)),
    };
    let mut labels = found.unwrap_or_else(|unfollowed| TableLabels {
        rest: model
            .inputs
            .iter()
            .flat_map(|name| input(name).every())
            .collect(),
        unfollowed,
        ..TableLabels::default()
    });
    if let Some(columns) = model.columns
        && !labels.resolved
    {
        for column in columns {
            labels
                .columns
                .insert(column.to_lowercase(), labels.rest.clone());
        }
        labels.rest.clear();
    }
    for (column, entry) in model.pii.entries() {
        if entry == PiiEntry::None {
            labels.cleared.insert(column.to_lowercase());
        }
    }
    labels
}

/// The labels of a resolved model. When a `*` passes a labelled table whose columns are not all
/// named, which leaves the model's columns unnamed, the part that is not followed: also once
/// stage 5 computed the columns of that table, as stage 4 could not check them.
fn resolved<'a>(
    entries: &[LineageEntry],
    input: &impl Fn(&str) -> &'a TableLabels,
) -> Result<TableLabels, Option<String>> {
    let mut labels = TableLabels {
        resolved: true,
        ..TableLabels::default()
    };
    for entry in entries {
        match entry {
            LineageEntry::Column { name, sources } => {
                let found: BTreeSet<PiiLabel> = sources
                    .iter()
                    .flat_map(
                        |InputColumn {
                             input: table,
                             column,
                         }| input(table).of(column),
                    )
                    .collect();
                labels.names.insert(name.clone());
                labels
                    .columns
                    .entry(name.clone())
                    .or_default()
                    .extend(found);
            }
            LineageEntry::Star {
                input: table,
                except,
            } => {
                let passed = input(table);
                if !passed.resolved && !passed.every().is_empty() {
                    return Err(Some(format!(
                        "a `*` over `{table}`, whose own code is not followed"
                    )));
                }
                for (column, found) in passed.labelled() {
                    if !except.contains(&column) {
                        labels.names.insert(column.clone());
                        labels.columns.entry(column).or_default().extend(found);
                    }
                }
                labels.pass_repeated(passed);
            }
        }
    }
    repeat(&mut labels, entries);
    Ok(labels)
}

/// Adds to `labels`, those of `entries`, the labelled columns that may be stored under a
/// numbered name.
fn repeat(labels: &mut TableLabels, entries: &[LineageEntry]) {
    let repeated = labels
        .columns
        .iter()
        .filter(|(name, found)| !found.is_empty() && is_repeated(entries, name));
    for (name, found) in repeated {
        let earlier = labels.repeated.entry(name.clone()).or_default();
        earlier.labels.extend(found);
        earlier.cleared.clear();
    }
}

/// Whether two of `entries` may be columns named `name`: the parse does not give the columns of
/// an input table.
fn is_repeated(entries: &[LineageEntry], name: &str) -> bool {
    let may_be = |entry: &&LineageEntry| match entry {
        LineageEntry::Column { name: output, .. } => output == name,
        LineageEntry::Star { except, .. } => !except.contains(name),
    };
    entries.iter().filter(may_be).count() > 1
}

/// The errors of the gold gate for the gold model `model` whose labels are `labels`: one
/// `MG-1010` per output column of `columns` labelled `pii` without an `allow` entry
/// (MG-REQ-1036.1).
#[must_use]
pub fn gold_gate<'a>(
    model: &str,
    labels: &TableLabels,
    pii: &ModelPii,
    columns: impl IntoIterator<Item = &'a String>,
) -> Vec<GateError> {
    let allowed: BTreeSet<String> = pii
        .entries()
        .filter(|(_, entry)| *entry == PiiEntry::Allow)
        .map(|(column, _)| column.to_lowercase())
        .collect();
    columns
        .into_iter()
        .filter(|column| {
            labels.of(column).contains(&PiiLabel::Pii) && !allowed.contains(&column.to_lowercase())
        })
        .map(|column| {
            let (message, fix) = refusal(labels, column);
            GateError {
                gate: Gate::Pii,
                code: GOLD_PII,
                model: Some(model.to_owned()),
                step: None,
                message,
                fix,
            }
        })
        .collect()
}

/// The message and the fix of the error of the gold column `column` of `labels`: for a model that
/// is not resolved, they also say which part is not followed, and what to do about a column
/// that is not personal (MG-REQ-1036.2).
fn refusal(labels: &TableLabels, column: &str) -> (String, String) {
    let message = format!("the gold column `{column}` is labelled `pii` and is not allowed");
    let entry = |decision: &str| {
        format!("pii = {{ {column} = {{ {decision} = true, reason = \"<why>\" }} }}")
    };
    let allow = entry("allow");
    if labels.resolved {
        return (message, allow);
    }
    let part = labels
        .unfollowed
        .as_deref()
        .unwrap_or("a part of its query");
    (
        format!(
            "{message}: Mergus does not follow {part}, so every column of the model takes the \
             labels of all that it reads"
        ),
        format!(
            "{allow}; or, if the column is not personal, {}, or name the column by its table in \
             a query that Mergus follows",
            entry("none")
        ),
    )
}
