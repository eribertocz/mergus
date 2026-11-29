//! Tests, contracts, monitors, gate decisions.
//!
//! [`read_checks`] parses the effective `checks` option of a model, each entry
//! `[block|warn] <test>(<arguments>)` with the tests of [`TESTS`] (MG-REQ-0801), through
//! [`parse_check`]. An unknown test or a malformed entry is a [`CheckError`] with its code and
//! the closest test. The SQL of `expr` is checked on the tree the `SqlParser` port gives for
//! `SELECT <text>`: it must parse, call no clock or random function such as `current_date` or
//! `now()`, and use no parameter but `$run_date` and `$run_time` (MG-REQ-0804).
//!
//! [`compile`] turns all the tests of a table into one query that reads the table once and
//! returns one `BIGINT` count of violations per test, then `checked_rows` (MG-REQ-0812). For
//! an incremental model by period, its [`Scope::Changed`] makes the row-level tests count only
//! the rows of the changed periods, while `unique` and `relationship` compare them with the
//! whole candidate table and the whole referenced model (MG-REQ-0814). The crate builds the
//! query; the runtime runs it, with the values of [`QualityQuery::bind`].

#![forbid(unsafe_code)]

mod check;
mod error;
mod expr;
mod query;
mod read;
mod syntax;

pub use check::{Action, Check, ExprParameter, RunParameter, TESTS, Test};
pub use error::{CheckError, LocatedError};
pub use query::{CompileError, Parameter, QualityQuery, Relation, Scope, compile};
pub use read::{CheckEntry, ReadError, read_checks};
pub use syntax::{CheckContext, parse_check};
