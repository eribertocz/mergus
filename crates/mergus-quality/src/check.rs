//! The checks of a table: those of its declaration, and what a `mergus.toml` watches
//! (MG-REQ-0808).

use mergus_project::Literal;

/// What a check that finds something does to the new version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// `severity: error`: the new version is not published.
    Block,
    /// `severity: warn`, and what a `mergus.toml` watches: it is published with a visible warning.
    Warn,
}

/// One check with what it compares with.
#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// `required`, which the columns of `key` are too: no empty value.
    Required {
        /// The column.
        column: String,
    },
    /// `key`: no two rows with the same values of the columns.
    Unique {
        /// The columns.
        columns: Vec<String>,
    },
    /// `key: []`: the table has exactly one row.
    OneRow,
    /// `allowed`: only the listed values.
    Allowed {
        /// The column.
        column: String,
        /// The values.
        values: Vec<Literal>,
    },
    /// `range`: no value out of the edges, which are in it.
    Range {
        /// The column.
        column: String,
        /// The least value.
        min: Option<Literal>,
        /// The largest value.
        max: Option<Literal>,
    },
    /// `reference`: another table has the values of each row.
    Reference {
        /// The columns.
        columns: Vec<String>,
        /// The other table, which may be the same one.
        table: String,
        /// Its columns, in the order of `columns`.
        target: Vec<String>,
    },
    /// `rows`: how many rows the table has.
    Rows {
        /// The fewest.
        min: Option<Literal>,
        /// The most.
        max: Option<Literal>,
    },
    /// `query`: a query that returns the bad rows.
    Query {
        /// The path of its code.
        path: String,
        /// The query, which reads the table as `result`.
        sql: String,
    },
    /// `row_count_change`: the row count changed by at most this percentage from the `row_count`
    /// of the table in the manifest the environment's pointer names.
    RowCountChange {
        /// The largest change allowed, in percent.
        max_percent: f64,
    },
    /// `freshness`: the newest value is at most this old when the run starts.
    Freshness {
        /// The column.
        column: String,
        /// The largest age allowed, in minutes.
        max_minutes: i64,
    },
}

impl Test {
    /// Whether the check judges each row of the table, so that its bad rows can be told.
    #[must_use]
    pub fn is_row_level(&self) -> bool {
        matches!(
            self,
            Self::Required { .. }
                | Self::Unique { .. }
                | Self::Allowed { .. }
                | Self::Range { .. }
                | Self::Reference { .. }
        )
    }

    /// Whether the check watches the runs and not the table: whether it is late or its rows change
    /// a lot. Only a `mergus.toml` has it (MG-REQ-0808.3).
    #[must_use]
    pub fn is_health(&self) -> bool {
        matches!(self, Self::RowCountChange { .. } | Self::Freshness { .. })
    }

    /// The rule of Pauta that a table that fails the check breaks (MG-REQ-0600.4): `None` for what
    /// a `mergus.toml` watches, which breaks none.
    #[must_use]
    pub fn rule(&self) -> Option<&'static str> {
        match self {
            Self::Required { .. } => Some("T206"),
            Self::Unique { .. } | Self::OneRow => Some("T207"),
            _ if self.is_health() => None,
            _ => Some("T209"),
        }
    }
}

/// One check of a table and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// Its action.
    pub action: Action,
    /// What it checks.
    pub test: Test,
}
