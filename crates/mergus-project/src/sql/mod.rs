//! The text of a `.sql` model as Mergus shows and formats it: its common table expressions and
//! its final query (MG-REQ-0671), and its one form (MG-REQ-0677).

pub(crate) mod lex;
pub(crate) mod name;
mod partition_by;
mod step;
mod steps;
mod with;
mod write;

pub(crate) use name::{identifier, unquoted};
pub use partition_by::{PARTITION_BY, PartitionBy};
pub use step::model_sql;
pub(crate) use step::type_sql;
pub use steps::{SqlSteps, StepHeader, WrittenStep, read_sql_steps};
pub use with::{WithNames, is_one_with};
pub use write::canonical_sql;

/// A line and a column of a text, both from 1, the column counted in Unicode scalar values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Position {
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl Position {
    /// The position of the byte `offset` of `text`; the start of the text when `offset` is
    /// not in it.
    pub(crate) fn of(text: &str, offset: usize) -> Self {
        let Some(before) = text.get(..offset) else {
            return Self { line: 1, column: 1 };
        };
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        Self {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
        }
    }
}
