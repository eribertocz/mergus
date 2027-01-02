//! Tests, contracts, monitors, gate decisions.
//!
//! [`read_checks`] gives the checks of a model: its key, its required columns and its `checks`, by
//! the declaration, and the `warnings` that a `mergus.toml` says (MG-REQ-0808). [`model_tests`]
//! reads those of the whole project and gives the texts that each fingerprint takes.
//!
//! [`compile`] turns all the checks of a table into one query that reads it once and returns one
//! `BIGINT` count of bad rows per check, then `checked_rows` (MG-REQ-0812). A `query` reads the
//! table by itself, as `result`. The crate builds the query; the runtime runs it, with the values
//! of [`QualityQuery::bind`].
//!
//! [`Gate`] decides step 1 of stage 6 on the [`TestResult`] of every test (MG-REQ-0803): a
//! failing check blocks the whole run with [`BROKEN`] and the rule of Pauta that it breaks
//! (MG-REQ-0600.4), or only warns. [`Gate::message`] names each failing test, its model, its
//! failing and total rows, up to three keys that [`compile_examples`] finds, and the manifest
//! that stays visible (MG-REQ-0816).
//!
//! [`compile_sample`] selects the first failing rows of a row-level test for operations
//! (MG-REQ-0815), and [`compile_profile`] the null ratio, approximate distinct count, minimum
//! and maximum of every column of a table (MG-REQ-0818). The monitors [`volume`] and
//! [`freshness`] judge a published table on its run history, as `warn` (MG-REQ-0817).
//!
//! [`Tried`] says how an example of a model ended, and what it says when it is not met
//! (MG-REQ-0660).
//!
//! [`propagate`] finds the tables a warning reaches: the warned tables and every table
//! downstream of one through lineage, of any layer (MG-REQ-0819.1).

#![forbid(unsafe_code)]

mod check;
mod gate;
mod lineage;
mod monitor;
mod query;
mod read;
mod tried;

pub use check::{Action, Check, Test};
pub use gate::{BROKEN, Examples, Gate, Outcome, Tally, TestResult};
pub use lineage::propagate;
pub use monitor::{
    MIN_MONITOR_HISTORY, MONITOR_HISTORY, Monitor, MonitorResult, MonitorStatus, freshness, volume,
};
pub use query::{
    CompileError, DEFAULT_FAILING_ROWS_SAMPLE, EXAMPLE_KEYS, Parameter, ProfileColumn,
    QualityQuery, Relation, compile, compile_examples, compile_profile, compile_sample,
    has_min_max,
};
pub use read::{CheckEntry, model_tests, read_checks};
pub use tried::Tried;
