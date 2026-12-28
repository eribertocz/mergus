//! The tests of a model and their actions (MG-REQ-0806).

use mergus_ports::SqlValue;

/// What a failed test does to the new version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// A test of `checks`: the new version is not published.
    Block,
    /// A test of `warnings`: the new version is published with a visible warning.
    Warn,
}

/// One test with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// `not_null`: no nulls. A column may be a DuckDB `GLOB` pattern, such as `*_id`,
    /// matched without case (MG-REQ-0806.2).
    NotNull {
        /// The column or the pattern, as written.
        pattern: String,
    },
    /// `unique`: no two rows with the same values of the columns.
    Unique {
        /// The columns.
        columns: Vec<String>,
    },
    /// `accepted_values`: only the listed values.
    AcceptedValues {
        /// The column.
        column: String,
        /// The accepted values.
        values: Vec<SqlValue>,
    },
    /// `relationship`: every value exists in another model.
    Relationship {
        /// The column of the tested table.
        column: String,
        /// The referenced model.
        model: String,
        /// The column of the referenced model.
        model_column: String,
    },
    /// `expect`: the condition is true for every row.
    Expr {
        /// The SQL condition.
        sql: String,
        /// The run parameters it uses, in the order of the text (MG-REQ-0804.2).
        parameters: Vec<ExprParameter>,
    },
    /// `row_count_change`: the row count changed by at most this percentage from
    /// the `row_count` of the table in the manifest the environment's pointer names.
    RowCountChange {
        /// The largest change allowed, in percent.
        max_percent: f64,
    },
    /// `freshness`: the newest value is at most this duration older than
    /// `$run_time`.
    Freshness {
        /// The column.
        column: String,
        /// The largest age allowed, in minutes.
        max_minutes: i64,
    },
}

impl Test {
    /// Whether the test is evaluated row by row, so that an incremental model evaluates it
    /// only on the changed periods (MG-REQ-0814).
    #[must_use]
    pub fn is_row_level(&self) -> bool {
        !matches!(self, Self::RowCountChange { .. } | Self::Freshness { .. })
    }
}

/// One test of a model: an item of `checks` or `warnings`.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// Its action: that of its table.
    pub action: Action,
    /// The test.
    pub test: Test,
}

/// A run parameter an `expect` may use (MG-REQ-0804.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunParameter {
    /// `$run_date`: the `DATE` of the run's start time in UTC.
    RunDate,
    /// `$run_time`: the run's start time, a `TIMESTAMP` in UTC.
    RunTime,
}

/// One use of a run parameter in the text of an `expect`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExprParameter {
    /// The byte offset of its `$` in the text.
    pub start: usize,
    /// The byte offset after its name.
    pub end: usize,
    /// The parameter.
    pub name: RunParameter,
}
