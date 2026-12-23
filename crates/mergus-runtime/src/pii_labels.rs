//! The PII labels of a read project, computed where they are needed, from the project and
//! each model's column lineage (MG-REQ-1035.6): the `pii` option checks of stage 2
//! (MG-REQ-1035.5), the gold gate of stage 4 (MG-REQ-1036.1), and both again in stage 6
//! for the models that are not resolved (MG-REQ-1035.7, MG-REQ-1036.2).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_manifest_v1::{PiiColumn, PiiColumnLabelsItem};
use mergus_plan::{ColumnLineage, GateError, InputColumn, LineageEntry, column_lineage};
use mergus_ports::{PortError, SqlParser};
use mergus_project::{ModelOptions, Publication, Source};
use mergus_security::{
    LabelModel, ModelPii, PiiLabel, PiiOptionError, TableLabels, gold_gate, project_labels,
};
use serde_json::Value;

use crate::ReadProject;

/// The labels of a read project, with each model's `pii` entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectPii {
    /// The labels of every raw table and model, by name.
    tables: BTreeMap<String, TableLabels>,
    /// The models: their `pii` entries and whether each is gold, by name.
    models: BTreeMap<String, (ModelPii, bool)>,
}

/// One model, as its labels need it.
#[derive(Clone, Copy, Debug)]
pub struct PiiModel<'a> {
    /// Its effective options.
    pub options: &'a ModelOptions,
    /// The text of its file.
    pub code: &'a str,
    /// The tables it reads: a model bare, a raw table as `raw.<table>`.
    pub inputs: &'a [String],
}

impl ProjectPii {
    /// Labels the models of `read`, as [`ProjectPii::of`] does.
    ///
    /// # Errors
    ///
    /// As [`ProjectPii::of`].
    pub fn of_read(
        read: &ReadProject,
        parser: &dyn SqlParser,
        columns: &BTreeMap<String, Vec<String>>,
    ) -> Result<Result<Self, Vec<PiiOptionError>>, PortError> {
        let models: Vec<PiiModel<'_>> = read
            .models
            .iter()
            .map(|model| PiiModel {
                options: &model.options,
                code: &model.code,
                inputs: &model.inputs,
            })
            .collect();
        Self::of(&models, &read.configuration.sources, parser, columns)
    }

    /// Labels `models`, whose `.sql` models `parser` parses, and the raw tables of `sources`;
    /// `columns` gives the real output columns of the models stage 5 computed, by name, and
    /// is empty before it.
    ///
    /// # Errors
    ///
    /// Fails with every `MG-1011` of the `pii` options (MG-REQ-1035.5), or with the error of
    /// the parser when it cannot be reached.
    pub fn of(
        models: &[PiiModel<'_>],
        sources: &[Source],
        parser: &dyn SqlParser,
        columns: &BTreeMap<String, Vec<String>>,
    ) -> Result<Result<Self, Vec<PiiOptionError>>, PortError> {
        let mut entries = BTreeMap::new();
        let mut lineages = Vec::with_capacity(models.len());
        let mut errors = Vec::new();
        for model in models {
            match ModelPii::of(model.options) {
                Ok(pii) => {
                    let gold = model.options.publication != Publication::Intermediate;
                    entries.insert(model.options.name.clone(), (pii, gold));
                }
                Err(found) => errors.extend(found),
            }
            let found = lineage(parser, &model.options.path, model.code)?;
            lineages.push(qualified(found, model.inputs));
        }
        if !errors.is_empty() {
            return Ok(Err(errors));
        }
        let none = ModelPii::default();
        let labelled: Vec<LabelModel<'_>> = models
            .iter()
            .zip(&lineages)
            .map(|(model, lineage)| LabelModel {
                name: &model.options.name,
                inputs: model.inputs,
                lineage,
                pii: entries
                    .get(&model.options.name)
                    .map_or(&none, |(pii, _)| pii),
                columns: columns.get(&model.options.name).map(Vec::as_slice),
            })
            .collect();
        let tables = project_labels(sources, &labelled);
        Ok(Ok(Self {
            tables,
            models: entries,
        }))
    }

    /// The labels of the table `name`: a model by name, a raw table as
    /// `raw.<source>__<table>`.
    #[must_use]
    pub fn labels(&self, name: &str) -> Option<&TableLabels> {
        self.tables.get(name)
    }

    /// The `pii` member of the manifest table of the model `model` whose columns are
    /// `columns`: each labelled column once, sorted by name, with its labels sorted; `None`
    /// when no column is labelled (MG-REQ-1037.1).
    #[must_use]
    pub fn member(&self, model: &str, columns: &[String]) -> Option<Vec<PiiColumn>> {
        let labels = self.tables.get(model)?;
        let labelled: BTreeMap<&str, BTreeSet<PiiLabel>> = columns
            .iter()
            .map(|column| (column.as_str(), labels.of(column)))
            .filter(|(_, labels)| !labels.is_empty())
            .collect();
        let member: Vec<PiiColumn> = labelled
            .into_iter()
            .map(|(column, labels)| PiiColumn {
                column: column.to_owned(),
                labels: labels
                    .into_iter()
                    .map(|label| match label {
                        PiiLabel::Pii => PiiColumnLabelsItem::Pii,
                        PiiLabel::Pseudonymized => PiiColumnLabelsItem::Pseudonymized,
                    })
                    .collect(),
            })
            .collect();
        (!member.is_empty()).then_some(member)
    }

    /// The `MG-1012` errors of stage 2: one per `pii` entry of a resolved model that names
    /// no output column its parse names (MG-REQ-1035.5, MG-REQ-1035.7). One that may be a
    /// labelled column stored under a numbered name is checked in stage 6.
    #[must_use]
    pub fn unknown_columns(&self) -> Vec<PiiOptionError> {
        self.models
            .iter()
            .filter_map(|(name, (pii, _))| {
                let labels = self.tables.get(name)?;
                labels
                    .is_resolved()
                    .then(|| pii.unknown(name, labels.names()))
                    .map(|mut unknown| {
                        unknown.retain(|error| !may_number(labels, error));
                        unknown
                    })
            })
            .flatten()
            .collect()
    }

    /// The `MG-1010` errors of the gold gate of stage 4, for the gold models that are
    /// resolved, on the output columns their parse names (MG-REQ-1036.1, MG-REQ-1036.2).
    #[must_use]
    pub fn gold_gate(&self) -> Vec<GateError> {
        self.models
            .iter()
            .filter(|(_, (_, gold))| *gold)
            .filter_map(|(name, (pii, _))| {
                let labels = self.tables.get(name)?;
                labels
                    .is_resolved()
                    .then(|| gold_gate(name, labels, pii, labels.names()))
            })
            .flatten()
            .collect()
    }

    /// The checks of step 1 of stage 6 for the models that are not resolved, and for the
    /// labelled columns stored under a numbered name (MG-REQ-0639), on their real output columns
    /// `columns`, by model: `MG-1012` for each `pii` entry that names none of
    /// them (MG-REQ-1035.7), and the gold gate's `MG-1010` for a gold one (MG-REQ-1036.2).
    #[must_use]
    pub fn stage6_errors(
        &self,
        columns: &BTreeMap<String, Vec<String>>,
    ) -> (Vec<PiiOptionError>, Vec<GateError>) {
        let mut unknown = Vec::new();
        let mut gate = Vec::new();
        for (name, (pii, gold)) in &self.models {
            let (Some(labels), Some(real)) = (self.tables.get(name), columns.get(name)) else {
                continue;
            };
            // Of a resolved model, only the columns its parse does not name are left.
            let left = |column: &str| !labels.is_resolved() || labels.may_number(column);
            let mut wrong = pii.unknown(name, real);
            wrong.retain(|error| !labels.is_resolved() || may_number(labels, error));
            unknown.extend(wrong);
            if *gold {
                let real = real.iter().filter(|column| left(column));
                gate.extend(gold_gate(name, labels, pii, real));
            }
        }
        (unknown, gate)
    }
}

/// Whether `error` is of an entry that names what may be a labelled column of `labels` stored
/// under a numbered name.
fn may_number(labels: &TableLabels, error: &PiiOptionError) -> bool {
    matches!(error, PiiOptionError::UnknownColumn { column, .. } if labels.may_number(column))
}

/// The column lineage of the model at `path` whose text is `code`: from its tree for a
/// `.sql` model, [`ColumnLineage::Opaque`] for a Python model (MG-REQ-1035.3).
fn lineage(parser: &dyn SqlParser, path: &str, code: &str) -> Result<ColumnLineage, PortError> {
    if !path.ends_with(".sql") {
        return Ok(ColumnLineage::Opaque);
    }
    let tree = parser.parse(code)?;
    Ok(serde_json::from_str::<Value>(&tree)
        .map_or(ColumnLineage::Opaque, |tree| column_lineage(&tree)))
}

/// `lineage` with each input as `inputs`, the resolved references of the model, names it: a raw
/// table or a seed that the model names without its schema is `raw.<table>` (MG-REQ-0676.1).
fn qualified(lineage: ColumnLineage, inputs: &[String]) -> ColumnLineage {
    let ColumnLineage::Resolved(entries) = lineage else {
        return lineage;
    };
    let named = |input: String| {
        let raw = format!("raw.{input}");
        if !inputs.contains(&input) && inputs.contains(&raw) {
            raw
        } else {
            input
        }
    };
    let entries = entries.into_iter().map(|entry| match entry {
        LineageEntry::Column { name, sources } => LineageEntry::Column {
            name,
            sources: sources
                .into_iter()
                .map(|source| InputColumn {
                    input: named(source.input),
                    column: source.column,
                })
                .collect(),
        },
        LineageEntry::Star { input, except } => LineageEntry::Star {
            input: named(input),
            except,
        },
    });
    ColumnLineage::Resolved(entries.collect())
}
