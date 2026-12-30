//! What the planner receives: the models of the read project and the caller's request.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use mergus_project::{Column, Effective, ReadModel, is_when_or_how};
use serde_json::{Value, json};

use crate::{Engine, Instant, ModelStep, Range};

/// The `max_parallel` the planner uses when the caller sets none (MG-REQ-0744.1).
pub const DEFAULT_MAX_PARALLEL: NonZeroU32 = NonZeroU32::MIN.saturating_add(3);

/// The options of a declaration that say nothing of its rows, so that no hash takes them.
const SAID: [&str; 3] = ["description", "owner", "tags"];

/// One model of the read project, as the planner needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanModel {
    /// The name of its table, `<schema>.<table>`.
    pub name: String,
    /// Its stable identifier (MG-REQ-0368).
    pub model_id: String,
    /// Its code (MG-REQ-0743): for a `.sql` model the [`crate::sql_code`] of its parsed tree
    /// (MG-REQ-1204.1), for a `.py` model the text of its file (MG-REQ-1204.2); CRLF is turned
    /// into LF.
    pub code: String,
    /// What decides its table besides its code, without origins (MG-REQ-0743): no option of a
    /// `mergus.toml` is there (MG-REQ-0391.3).
    pub config: BTreeMap<String, Value>,
    /// The table of each of its inputs, by its local name.
    pub inputs: BTreeMap<String, String>,
    /// Whether it is published (MG-REQ-0389).
    pub published: bool,
    /// Its steps, in execution order: one step named like the model for a `.sql` model
    /// (MG-REQ-0631.2). A model with none gets no segments.
    pub steps: Vec<ModelStep>,
}

impl PlanModel {
    /// Builds the model from what `mergus-project` read of it. A `.sql` model is one DuckDB step
    /// named like the model (MG-REQ-0631.2); a Python model gets no step here. Its tests are one
    /// text each, whichever form writes it (MG-REQ-0806.8).
    #[must_use]
    pub fn from_project(read: &ReadModel) -> Self {
        let mut config = effective_config(read);
        if read.tests.is_empty() {
            config.remove("checks");
        } else {
            config.insert("checks".to_owned(), Value::from(read.tests.as_slice()));
        }
        Self {
            name: read.options.name.clone(),
            model_id: read.identifier.as_str().to_owned(),
            code: lf_text(&read.definition_code),
            config,
            inputs: read.tables(),
            published: read.options.is_published(),
            steps: sql_step(read),
        }
    }

    /// The tables it reads, each once, in the order of their names.
    pub(crate) fn tables(&self) -> impl Iterator<Item = &str> {
        let tables: BTreeSet<&str> = self.inputs.values().map(String::as_str).collect();
        tables.into_iter()
    }
}

/// The one step of a `.sql` model, named like the model, on DuckDB (MG-REQ-0631.2); none for
/// a Python model, whose steps the caller gives.
fn sql_step(read: &ReadModel) -> Vec<ModelStep> {
    if read.query.is_none() {
        return Vec::new();
    }
    vec![ModelStep {
        name: read.options.name.clone(),
        engine: Engine::Duckdb,
        columns: Vec::new(),
        reads: Vec::new(),
    }]
}

/// Returns `text` with every CRLF turned into LF (MG-REQ-0743).
#[must_use]
pub fn lf_text(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// What decides the table of `read` besides its code (MG-REQ-0743): the options of its
/// declaration, without origins, its columns, and the function of its code when it has one. What
/// says when and how it runs is not there (MG-REQ-0391.3), nor what only describes it.
#[must_use]
pub fn effective_config(read: &ReadModel) -> BTreeMap<String, Value> {
    let options = read.options.options.iter();
    let deciding = options.filter(|(name, _)| !is_when_or_how(name) && !SAID.contains(&&***name));
    let mut config: BTreeMap<String, Value> = deciding
        .map(|(name, effective)| {
            let value = match effective {
                Effective::Single(setting) => setting.value.clone(),
                Effective::List(items) => items.iter().map(|item| item.value.clone()).collect(),
            };
            (name.clone(), value)
        })
        .collect();
    let columns: Vec<Value> = read.declaration.columns.iter().map(column).collect();
    config.insert("columns".to_owned(), Value::from(columns));
    if read.query.is_none()
        && let Some(code) = read.declaration.code_of("python")
    {
        config.insert("function".to_owned(), Value::from(code.function.as_str()));
    }
    config
}

/// The declared `column`, as a hash takes it.
fn column(column: &Column) -> Value {
    json!({ "name": column.name, "type": column.data_type.duckdb(), "required": column.required })
}

/// What only the caller knows (MG-REQ-0744.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRequest {
    /// The version of Mergus making the plan.
    pub mergus_version: String,
    /// The environment the plan is for (MG-REQ-0296.5).
    pub environment: String,
    /// The most steps of one parallel group.
    pub max_parallel: NonZeroU32,
    /// The names of the selected models.
    pub selected: BTreeSet<String>,
    /// The fingerprints of the available results; none from the CLI in 0.2.
    pub available: BTreeSet<String>,
    /// The definition hash of each model whose result the environment reads from `prod`, by
    /// model name: a model whose own definition equals it is skipped (MG-REQ-1203.2).
    pub reuse: BTreeMap<String, String>,
    /// The stored intermediates of the store, by the name of their table, which is the
    /// [`crate::physical_name`] of the model (MG-REQ-0526.1).
    pub stored: BTreeMap<String, StoredTable>,
    /// Whether the steps computed store their intermediates; `mergus preview` stores none, so a
    /// result in work is enough for it (MG-REQ-0680).
    pub stores: bool,
    /// The version of each input that is not a model, by input name: the raw token of a raw
    /// table (`raw.<table>`), `None` before its first load, or the hash of a seed
    /// (MG-REQ-0711.1). An input with no entry stops the plan (MG-REQ-0711.3).
    pub versions: BTreeMap<String, Option<String>>,
    /// The version of each engine, by name.
    pub engines: BTreeMap<String, String>,
    /// The affected periods of each model incremental by period, by model name
    /// (MG-REQ-0652.2): the periods of the partition values of the input rows read since the
    /// last run, and every period as one range for a changed input without the partition
    /// column. An empty list recomputes no period. A model with no entry is computed whole,
    /// and its step names no period.
    pub affected: BTreeMap<String, Vec<Range>>,
    /// The instant the run starts, which the plan reads no clock for (MG-REQ-0004): the last
    /// `lookback` periods of a model incremental by period end with the period holding it
    /// (MG-REQ-0655.1). Without it, no lookback period is added.
    pub run_start: Option<Instant>,
    /// The backfills of the run, by model name (MG-REQ-0657).
    pub backfill: BTreeMap<String, Backfill>,
    /// Whether the run confirms the rebuild of history tables (MG-REQ-0665), which a backfill
    /// of a `history` model needs (MG-REQ-0657.4).
    pub history_rebuild_confirmed: bool,
}

/// What the planner needs of the row of one stored intermediate (MG-REQ-0526.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredTable {
    /// The fingerprint of the model its rows are the result of.
    pub fingerprint: String,
    /// Whether the environment of the plan never replaces it: the row names another one, and
    /// this one is not `prod` (MG-REQ-0526.4).
    pub kept: bool,
}

/// The range of `mergus backfill <model> --from <date> [--to <date>]` (MG-REQ-0657.1). The
/// plan widens it to whole periods of the model's grain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backfill {
    /// `--from`.
    pub from: Instant,
    /// `--to`, or the run's start without `--to`. Not before `from`.
    pub to: Instant,
}

impl PlanRequest {
    /// A request for `selected` with the default `max_parallel`, no available result, no
    /// reused definition, no stored intermediate, no input version, no engine
    /// version, no row estimate, no affected period, no run start, no backfill, and no history rebuild confirmed.
    #[must_use]
    pub fn new(mergus_version: &str, environment: &str, selected: BTreeSet<String>) -> Self {
        Self {
            mergus_version: mergus_version.to_owned(),
            environment: environment.to_owned(),
            max_parallel: DEFAULT_MAX_PARALLEL,
            selected,
            available: BTreeSet::new(),
            reuse: BTreeMap::new(),
            stored: BTreeMap::new(),
            stores: true,
            versions: BTreeMap::new(),
            engines: BTreeMap::new(),
            affected: BTreeMap::new(),
            run_start: None,
            backfill: BTreeMap::new(),
            history_rebuild_confirmed: false,
        }
    }
}
