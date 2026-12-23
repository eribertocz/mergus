//! Tests, contracts, monitors, gate decisions.
//!
//! [`read_checks`] reads the tests of a model from its effective `checks` and `warnings`: the
//! items of the tables `[<model>.checks]` and `[<model>.warnings]` (MG-REQ-0806), and the
//! entries of the deprecated list, `[block|warn] <test>(<arguments>)` with the tests of
//! [`TESTS`] (MG-REQ-0801), through [`parse_check`]. [`model_tests`] checks those of the whole
//! project and gives the texts of each fingerprint, and [`rewrite_checks`] writes a list as
//! tables. An unknown test or a malformed entry is a [`CheckError`] with its code and
//! the closest test. The SQL of `expr` is checked on the tree the `SqlParser` port gives for
//! `SELECT <text>`: it must parse, call no clock or random function such as `current_date` or
//! `now()`, and use no parameter but `$run_date` and `$run_time` (MG-REQ-0804). It must read
//! only the row it tests: no subquery, table function, table reference or function such as
//! `getenv` (MG-REQ-0807).
//!
//! [`compile`] turns all the tests of a table into one query that reads the table once and
//! returns one `BIGINT` count of violations per test, then `checked_rows` (MG-REQ-0812). For
//! an incremental model by period, its [`Scope::Changed`] makes the row-level tests count only
//! the rows of the changed periods, while `unique` and `relationship` compare them with the
//! whole candidate table and the whole referenced model (MG-REQ-0814). The crate builds the
//! query; the runtime runs it, with the values of [`QualityQuery::bind`].
//!
//! [`Gate`] decides step 1 of stage 6 on the [`TestResult`] of every test (MG-REQ-0803): a
//! failing test without prefix or with `block` blocks the whole run with [`BLOCKED`], a
//! failing `warn` test only warns. [`Gate::message`] names each failing test, its model, its
//! failing and total rows, up to three keys that [`compile_examples`] finds, and the manifest
//! that stays visible (MG-REQ-0816).
//!
//! [`compile_sample`] selects the first failing rows of a row-level test for the ops zone
//! (MG-REQ-0815), and [`compile_profile`] the null ratio, approximate distinct count, minimum
//! and maximum of every column of a table (MG-REQ-0818). The monitors [`volume`] and
//! [`freshness`] judge a published table on its run history, as `warn` (MG-REQ-0817).
//!
//! [`propagate`] finds the tables a warning reaches: the warned tables and every table
//! downstream of one through lineage, of any layer (MG-REQ-0819.1).

#![forbid(unsafe_code)]

mod check;
mod error;
mod expr;
mod gate;
mod lineage;
mod monitor;
mod query;
mod read;
mod row;
mod syntax;

pub use check::{Action, Check, ExprParameter, RunParameter, TESTS, Test};
pub use error::{CheckError, LocatedError};
pub use gate::{BLOCKED, Examples, Gate, Outcome, Tally, TestResult};
pub use lineage::propagate;
pub use monitor::{
    MIN_MONITOR_HISTORY, MONITOR_HISTORY, Monitor, MonitorResult, MonitorStatus, freshness, volume,
};
pub use query::{
    CompileError, DEFAULT_FAILING_ROWS_SAMPLE, EXAMPLE_KEYS, MAX_FAILING_ROWS_SAMPLE, Parameter,
    ProfileColumn, QualityQuery, Relation, Scope, compile, compile_examples, compile_profile,
    compile_sample, example_columns, has_min_max, profile_scope,
};
pub use read::{CheckEntry, ReadError, model_tests, named_models, read_checks};
pub use syntax::{
    CheckContext, Rewritten, TestTables, matches_column, parse_check, rewrite_checks,
};
