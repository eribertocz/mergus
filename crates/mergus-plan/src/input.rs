//! What the planner receives: the models of the read project and the caller's request.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use mergus_project::{Effective, Identifier, ModelOptions, Publication};
use serde_json::Value;

use crate::{Engine, Instant, ModelStep, Range};

/// The `max_parallel` the planner uses when the caller sets none (MG-REQ-0744.1).
pub const DEFAULT_MAX_PARALLEL: NonZeroU32 = NonZeroU32::MIN.saturating_add(3);

/// The microseconds of a day.
const MICROS_PER_DAY: i64 = 86_400_000_000;

/// One model of the read project, as the planner needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanModel {
    /// The model name.
    pub name: String,
    /// Its stable identifier (MG-REQ-0368).
    pub model_id: String,
    /// Its code (MG-REQ-0743): for a `.sql` model the [`crate::sql_code`] of its parsed tree
    /// (MG-REQ-1204.1), for a `.py` model the text of its file (MG-REQ-1204.2); CRLF is turned
    /// into LF.
    pub code: String,
    /// Its effective option values, without origins (MG-REQ-0743).
    pub config: BTreeMap<String, Value>,
    /// The tables it reads, resolved: lowercase, a model bare, a raw table as `raw.<table>`.
    /// A Python model reads none in 0.2.
    pub inputs: BTreeSet<String>,
    /// Whether it is published (MG-REQ-0304).
    pub published: bool,
    /// Its steps, in execution order: one step named like the model for a `.sql` model
    /// (MG-REQ-0631.2). A model with none gets no segments.
    pub steps: Vec<ModelStep>,
}

impl PlanModel {
    /// Builds the model from what `mergus-project` read: its effective options, its
    /// identifier, its code (the [`crate::sql_code`] of a `.sql` model's tree, a `.py` model's
    /// text) and its resolved references
    /// ([`mergus_project::read_model_reads`]; none for a Python model). A `.sql` model is
    /// one DuckDB step named like the model (MG-REQ-0631.2); a Python model gets no step here.
    #[must_use]
    pub fn from_project(
        options: &ModelOptions,
        identifier: &Identifier,
        code: &str,
        references: &[String],
    ) -> Self {
        Self {
            name: options.name.clone(),
            model_id: identifier.as_str().to_owned(),
            code: lf_text(code),
            config: effective_config(options),
            inputs: references.iter().cloned().collect(),
            published: options.publication != Publication::Intermediate,
            steps: sql_step(options),
        }
    }

    /// The model with `tests`, one text per test whichever form writes it, as the value of
    /// `checks` its hashes take (MG-REQ-0806.8). A model without tests stays as it is.
    #[must_use]
    pub fn with_tests(mut self, tests: &[String]) -> Self {
        if !tests.is_empty() {
            self.config.insert("checks".to_owned(), Value::from(tests));
            self.config.remove("warnings");
        }
        self
    }
}

/// The one step of a `.sql` model, named like the model, on DuckDB (MG-REQ-0631.2); none for
/// a Python model, whose steps the caller gives.
fn sql_step(options: &ModelOptions) -> Vec<ModelStep> {
    if options.path.ends_with(".sql") {
        vec![ModelStep {
            name: options.name.clone(),
            engine: Engine::Duckdb,
            columns: Vec::new(),
            reads: Vec::new(),
            detected: Vec::new(),
        }]
    } else {
        Vec::new()
    }
}

/// Returns `text` with every CRLF turned into LF (MG-REQ-0743).
#[must_use]
pub fn lf_text(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Returns the effective option values of `options`, without origins (MG-REQ-0743): a list
/// option keeps the union order of MG-REQ-0333.
#[must_use]
pub fn effective_config(options: &ModelOptions) -> BTreeMap<String, Value> {
    options
        .options
        .iter()
        .map(|(name, effective)| {
            let value = match effective {
                Effective::Single(setting) => setting.value.clone(),
                Effective::List(items) => {
                    Value::Array(items.iter().map(|item| item.value.clone()).collect())
                }
            };
            (name.clone(), value)
        })
        .collect()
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
    /// The stored intermediates of the raw store, by the name of their table, which is the
    /// [`crate::physical_name`] of the model (MG-REQ-0526.1).
    pub stored: BTreeMap<String, StoredTable>,
    /// Whether the steps computed store their intermediates; `mergus preview` stores none, so a
    /// result in work is enough for it (MG-REQ-0680).
    pub stores: bool,
    /// The project parameters each model reads, by model name, each by its name to its
    /// [`crate::parameter_entry`] (MG-REQ-0696); a model that reads none has no entry.
    pub parameters: BTreeMap<String, BTreeMap<String, Value>>,
    /// The values of the run parameters each model reads that change from run to run, by model
    /// name, as [`PlanRequest::parameters`]: they enter its fingerprint (MG-REQ-0711), and
    /// never its definition (MG-REQ-1201.1).
    pub run_parameters: BTreeMap<String, BTreeMap<String, Value>>,
    /// The version of each input that is not a model, by input name: the raw token of a raw
    /// table (`raw.<table>`), `None` before its first load, the hash of a seed or of a macro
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
    /// reused definition, no stored intermediate, no parameter, no input version, no engine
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
            parameters: BTreeMap::new(),
            run_parameters: BTreeMap::new(),
            versions: BTreeMap::new(),
            engines: BTreeMap::new(),
            affected: BTreeMap::new(),
            run_start: None,
            backfill: BTreeMap::new(),
            history_rebuild_confirmed: false,
        }
    }

    /// The value of `$run_time`: the start of the run in microseconds since 1970-01-01
    /// 00:00:00 UTC (MG-REQ-0603), zero without [`PlanRequest::run_start`].
    #[must_use]
    pub fn run_time(&self) -> i64 {
        let seconds = self.run_start.map_or(0, Instant::unix_seconds);
        seconds.saturating_mul(1_000_000)
    }

    /// The value of `$run_date`: the day of [`PlanRequest::run_time`], in days since
    /// 1970-01-01.
    #[must_use]
    pub fn run_date(&self) -> i32 {
        i32::try_from(self.run_time().div_euclid(MICROS_PER_DAY)).unwrap_or_default()
    }
}
