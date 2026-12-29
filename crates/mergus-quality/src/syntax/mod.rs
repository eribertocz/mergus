//! The syntax of a test: an item of the tables of tests (MG-REQ-0806), with no
//! non-deterministic function (MG-REQ-0804) and no read outside the row (MG-REQ-0807).

mod glob;
mod item;
mod table;

use mergus_contracts::{Text, text};
use std::collections::BTreeSet;

use mergus_ports::{PortError, SqlParser, SqlText};

use crate::expr::{self, Refusal};
use crate::{CheckError, Test};
pub use glob::matches_column;
pub(crate) use item::texts;
pub use table::parse_check;
pub(crate) use table::{named, text as table_text};

/// What a test is checked against.
#[derive(Clone, Copy)]
pub struct CheckContext<'a> {
    /// The parser of the SQL of `expect` (MG-REQ-0193).
    pub parser: &'a dyn SqlParser,
    /// The names of the models the project defines, for `relationship`.
    pub models: &'a BTreeSet<String>,
}

/// The `expect` of the SQL `sql`, checked on its tree (MG-REQ-0804, MG-REQ-0807), for the test
/// written as `entry`, whose malformed error `malformed` gives.
fn expression(
    entry: &str,
    sql: &str,
    context: &CheckContext<'_>,
    malformed: &dyn Fn(Text) -> CheckError,
) -> Result<Result<Test, CheckError>, PortError> {
    let tree = context.parser.parse_select_list(sql)?;
    let entry = entry.to_owned();
    Ok(match expr::check(sql, &tree) {
        Ok(parameters) => {
            let negated = context
                .parser
                .parse_select_list(expr::negated(&SqlText::external(sql)).as_str())?;
            if expr::splices(&negated) {
                Ok(Test::Expr {
                    sql: sql.to_owned(),
                    parameters,
                })
            } else {
                Err(malformed(text!("quality-not-one-sql")))
            }
        }
        Err(Refusal::Malformed(reason)) => Err(malformed(reason)),
        Err(Refusal::OutsideRow(construct)) => Err(CheckError::OutsideRow { entry, construct }),
        Err(Refusal::Clock(function)) => Err(CheckError::NonDeterministic { entry, function }),
    })
}
