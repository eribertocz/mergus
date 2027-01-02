//! The `lineage` rows of a run: what each model it computed reads (MG-REQ-1122.6).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_plan_v1::Step;
use mergus_plan::{
    Cleared, ColumnLineage, InputColumn, LineageEntry, Plan, Storage, column_lineage,
};
use mergus_ports::{PortError, SqlParser};
use mergus_project::{ReadModel, ReadProject, comparable};
use mergus_publish::ResultRecord;
use serde_json::{Map, Value, json};

use super::{Rows, RunProgress, Stage, examples};
use crate::compute::Described;
use crate::{Adopted, Executed, RunError, Work};
use crate::{CycleError, StepEnd, StepEvents};

/// The names of the columns of the results of the models, and of the raw tables and seeds they
/// read, in order, by lowercase name.
pub(super) struct Columns(BTreeMap<String, Vec<String>>);

impl Columns {
    /// Those of `described`.
    pub(super) fn of(described: &Described<'_>) -> Self {
        let raw = described.tables.raw.iter().map(|(name, columns)| {
            let columns = columns.iter().map(|column| column.name.clone()).collect();
            (name.to_lowercase(), columns)
        });
        let models = described.tables.models.iter().map(|(name, schema)| {
            let fields = schema.fields().iter();
            let columns = fields.map(|field| field.name().clone()).collect();
            (name.to_lowercase(), columns)
        });
        Self(raw.chain(models).collect())
    }

    /// The columns of `table`; `None` when they are not known.
    fn of_table(&self, table: &str) -> Option<&[String]> {
        self.0.get(&table.to_lowercase()).map(Vec::as_slice)
    }

    /// The name of the column `lowercase` of `table`, as the table has it.
    fn stored(&self, table: &str, lowercase: &str) -> String {
        self.of_table(table)
            .unwrap_or_default()
            .iter()
            .find(|name| name.to_lowercase() == lowercase)
            .cloned()
            .unwrap_or_else(|| lowercase.to_owned())
    }

    /// Each output column of `entries`, in order, by its lowercase name, with the input columns
    /// it takes, a `*` expanded; `None` when a `*` takes a table whose columns are not known.
    fn expanded(&self, entries: Vec<LineageEntry>) -> Option<Vec<(String, BTreeSet<InputColumn>)>> {
        let mut outputs = Vec::new();
        for entry in entries {
            match entry {
                LineageEntry::Column { name, sources } => outputs.push((name, sources)),
                LineageEntry::Star { input, except } => {
                    let columns = self
                        .of_table(&input)?
                        .iter()
                        .map(|name| name.to_lowercase());
                    let passed = columns.filter(|name| !except.contains(name));
                    outputs.extend(passed.map(|column| {
                        let input = input.clone();
                        (
                            column.clone(),
                            BTreeSet::from([InputColumn { input, column }]),
                        )
                    }));
                }
            }
        }
        Some(outputs)
    }
}

/// The events of stage 5, with the models it computed.
pub(super) struct Computed<'e, E> {
    /// Where they go.
    pub(super) events: &'e mut E,
    /// Those whose step succeeded, in the order they ended.
    pub(super) models: Vec<String>,
}

impl<E: StepEvents> StepEvents for Computed<'_, E> {
    fn started(&mut self, step: &Step) {
        self.events.started(step);
    }

    fn finished(&mut self, step: &Step, end: &StepEnd) {
        if end.succeeded {
            self.models.push(step.model.clone());
        }
        self.events.finished(step, end);
    }

    fn tested(&mut self, record: &ResultRecord) {
        self.events.tested(record);
    }
}

/// Runs the steps of the plan `adopted`, which passed the gates, with `work`, once the examples of
/// those it skips are met: how it ended, and the models whose step succeeded.
pub(super) fn executed<P: RunProgress>(
    stage: &Stage<'_, '_>,
    (adopted, cleared): (&Adopted<'_>, &Cleared),
    mut work: Work<'_>,
    progress: &mut P,
) -> Result<(Result<Executed, RunError>, Vec<String>), CycleError> {
    let mut computed = Computed {
        events: &mut *progress,
        models: Vec::new(),
    };
    let run = stage.cycle;
    let outcome = match examples::of_skipped(stage, adopted.plan(), &work) {
        // A cancelled run says so, whatever the examples said then.
        Err(failure) if !run.cancel().is_cancelled() => Err(RunError::Step(failure)),
        _ => run.execute_with_events(adopted, cleared, &mut work, &mut computed),
    };
    let models = computed.models;
    progress.executed()?;
    Ok((outcome, models))
}

/// The models whose lineage the run of `plan` writes: those of `computed`, and, when it
/// `ended` well, those it publishes with the unpublished ones they read, computed or not, so
/// that the run of a manifest entry holds the whole lineage of the entry (MG-REQ-1122.6).
pub(super) fn written<'r>(
    read: &'r ReadProject,
    plan: &Plan,
    computed: &'r [String],
    ended: bool,
) -> BTreeSet<&'r str> {
    let models: BTreeMap<&str, &ReadModel> = read
        .models
        .iter()
        .map(|model| (model.options.name.as_str(), model))
        .collect();
    let steps = plan.document().steps.iter().filter(|_| ended);
    let published = |name: &str| plan.storage(name) == Some(Storage::Published);
    let mut pending: Vec<&str> = steps
        .filter(|step| published(&step.model))
        .filter_map(|step| models.get_key_value(step.model.as_str()))
        .map(|(name, _)| *name)
        .collect();
    let mut written: BTreeSet<&str> = computed.iter().map(String::as_str).collect();
    let mut followed = BTreeSet::new();
    while let Some(name) = pending.pop() {
        written.insert(name);
        let Some(model) = models.get(name).filter(|_| followed.insert(name)) else {
            continue;
        };
        let inputs = model
            .inputs
            .iter()
            .filter_map(|input| models.get(input.as_str()));
        let unpublished = inputs.filter(|input| !input.options.is_published());
        pending.extend(unpublished.map(|input| input.options.name.as_str()));
    }
    written
}

/// The `lineage` rows of each model of `written`, whose results have `columns`
/// (MG-REQ-1122.6).
///
/// # Errors
///
/// Fails when the SQL parser cannot be reached.
pub(super) fn of_models(
    parser: &dyn SqlParser,
    (read, columns): (&ReadProject, &Columns),
    written: &BTreeSet<&str>,
) -> Result<Rows, CycleError> {
    let models = read.models.iter();
    let mut found = Rows::new();
    for model in models.filter(|model| written.contains(model.options.name.as_str())) {
        let rows = rows(parser, model, columns);
        found.extend(rows.map_err(|error| CycleError::Internal(error.text()))?);
    }
    Ok(found)
}

/// The rows of `model`: one per column and input column its parse gives, or one without columns
/// per input table when it gives none, as for a Python model (MG-REQ-1122.4).
fn rows(parser: &dyn SqlParser, model: &ReadModel, columns: &Columns) -> Result<Rows, PortError> {
    let name = model.options.name.as_str();
    let mut outputs = columns.expanded(parsed(parser, model)?).unwrap_or_default();
    // Each has the name that the declaration gives it. A parse that does not give one entry per
    // column does not say which one each entry is.
    let own = columns.of_table(name).unwrap_or_default();
    let declared = |output: &str| {
        let output = comparable(output);
        own.iter().find(|name| comparable(name) == output).cloned()
    };
    let names: Option<Vec<String>> = outputs.iter().map(|(name, _)| declared(name)).collect();
    match names.filter(|names| names.len() == own.len()) {
        Some(names) => {
            for ((output, _), name) in outputs.iter_mut().zip(names) {
                *output = name;
            }
        }
        None => outputs.clear(),
    }
    let mut rows = Rows::new();
    for (column, sources) in &outputs {
        rows.extend(sources.iter().map(|source| {
            let input = columns.stored(&source.input, &source.column);
            row(name, Some(column), (&source.input, Some(&input)))
        }));
    }
    if rows.is_empty() {
        let inputs: BTreeSet<&String> = model.inputs.iter().collect();
        rows.extend(
            inputs
                .into_iter()
                .map(|input| row(name, None, (input, None))),
        );
    }
    Ok(rows)
}

/// The entries of the parse of `model`; none for a Python model and for a parse that does not
/// resolve.
fn parsed(parser: &dyn SqlParser, model: &ReadModel) -> Result<Vec<LineageEntry>, PortError> {
    if !model.options.path.ends_with(".sql") {
        return Ok(Vec::new());
    }
    let tree = parser.parse(&model.code)?;
    let lineage = serde_json::from_str(&tree)
        .map_or(ColumnLineage::Opaque { part: None }, |tree| {
            column_lineage(&tree)
        });
    Ok(match lineage.qualified(&model.tables()) {
        ColumnLineage::Resolved(entries) => entries,
        ColumnLineage::Opaque { .. } => Vec::new(),
    })
}

/// The row that says that `column` of `model` reads `input_column` of `input`.
fn row(
    model: &str,
    column: Option<&String>,
    (input, input_column): (&str, Option<&String>),
) -> Map<String, Value> {
    let members = [
        ("model", json!(model)),
        ("column_name", json!(column)),
        ("input_table", json!(input)),
        ("input_column", json!(input_column)),
    ];
    members
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}
