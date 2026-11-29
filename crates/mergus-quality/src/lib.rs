//! Tests, contracts, monitors, gate decisions.
//!
//! [`read_checks`] parses the effective `checks` option of a model, each entry
//! `[block|warn] <test>(<arguments>)` with the tests of [`TESTS`] (MG-REQ-0801), through
//! [`parse_check`]. An unknown test, a malformed entry or a non-deterministic function such
//! as `current_date` or `now()` is a [`CheckError`] with its code and, when there is one, the
//! closest test (MG-REQ-0804).
//!
//! [`compile`] turns all the tests of a table into one query that reads the table once and
//! counts the violations of each test (MG-REQ-0812). For an incremental model, its
//! [`Scope::Changed`] makes the row-level tests count only the rows of the changed periods,
//! while `unique` and `relationship` compare them with the existing rows (MG-REQ-0814). The
//! crate builds the query; the runtime runs it.

#![forbid(unsafe_code)]

mod check;
mod clock;
mod error;
mod query;
mod read;
mod syntax;

pub use check::{Action, Check, TESTS, Test};
pub use error::{CheckError, LocatedError};
pub use query::{Parameter, QualityQuery, Relation, Scope, compile};
pub use read::{CheckEntry, read_checks};
pub use syntax::parse_check;
