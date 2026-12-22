//! The tests of `quality/tests.md` and their actions (MG-REQ-0801).

use mergus_ports::SqlValue;

/// The names of the tests of `quality/tests.md`, sorted.
pub const TESTS: [&str; 8] = [
    "accepted_values",
    "expr",
    "freshness",
    "not_null",
    "range",
    "relationship",
    "row_count_change",
    "unique",
];

/// What a failed test does to the new version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// No prefix or `block`: the new version is not published (the default).
    Block,
    /// `warn`: the new version is published with a visible warning.
    Warn,
}

/// One test with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// `not_null(cols)`: no nulls. A column may be a DuckDB `GLOB` pattern, such as `*_id`,
    /// matched without case (MG-REQ-0806.2).
    NotNull {
        /// The columns and patterns, as written.
        columns: Vec<String>,
    },
    /// `unique(cols)`: no two rows with the same values of the columns.
    Unique {
        /// The columns.
        columns: Vec<String>,
    },
    /// `accepted_values(col, [values])`: only the listed values.
    AcceptedValues {
        /// The column.
        column: String,
        /// The accepted values.
        values: Vec<SqlValue>,
    },
    /// `range(col, min=, max=)`: every value between the bounds, both included.
    Range {
        /// The column.
        column: String,
        /// The lower bound, when given.
        min: Option<SqlValue>,
        /// The upper bound, when given.
        max: Option<SqlValue>,
    },
    /// `relationship(col, model.col)`: every value exists in another model.
    Relationship {
        /// The column of the tested table.
        column: String,
        /// The referenced model.
        model: String,
        /// The column of the referenced model.
        model_column: String,
    },
    /// `expr('<sql boolean>')`: the condition is true for every row.
    Expr {
        /// The SQL condition, without its quotes.
        sql: String,
        /// The run parameters it uses, in the order of the text (MG-REQ-0804.2).
        parameters: Vec<ExprParameter>,
    },
    /// `row_count_change(max=<pct>)`: the row count changed by at most `max` percent from
    /// the `row_count` of the table in the manifest the environment's pointer names.
    RowCountChange {
        /// The largest change allowed, in percent.
        max_percent: f64,
    },
    /// `freshness(col, max=<duration>)`: the newest value is at most `max` older than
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

/// One test of a model: an item of `checks` or `warnings`, or a `checks` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// Its action: that of its table, or of the prefix of its entry.
    pub action: Action,
    /// The test.
    pub test: Test,
}

/// A run parameter an `expr` may use (MG-REQ-0804.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunParameter {
    /// `$run_date`: the `DATE` of the run's start time in UTC.
    RunDate,
    /// `$run_time`: the run's start time, a `TIMESTAMP` in UTC.
    RunTime,
}

/// One use of a run parameter in the text of an `expr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExprParameter {
    /// The byte offset of its `$` in the text.
    pub start: usize,
    /// The byte offset after its name.
    pub end: usize,
    /// The parameter.
    pub name: RunParameter,
}
