//! The tables of operations, of the contract `mergus_operations` 1.0.0: their columns, types and
//! nullability, in order (MG-REQ-0275, MG-REQ-0536).

use mergus_ports::{SqlText, quote_identifier, sql};

/// The name of the contract (MG-REQ-0536.1).
pub const CONTRACT: &str = "mergus_operations";

/// The version of the contract.
pub const CONTRACT_VERSION: &str = "1.0.0";

/// The name of the row of `contract` that holds the state version of operations
/// (MG-REQ-1541.4).
pub const STATE: &str = "state_version";

/// One column of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    /// Its name.
    pub name: &'static str,
    /// Its type.
    pub kind: ColumnKind,
    /// Whether it may be null.
    pub nullable: bool,
}

/// The type of a column of a table, as the contract writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    /// `VARCHAR`.
    Varchar,
    /// The text of a JSON value, stored as `VARCHAR`.
    Json,
    /// `BIGINT`.
    BigInt,
    /// `INTEGER`.
    Integer,
    /// `DOUBLE`.
    Double,
    /// `TIMESTAMP`.
    Timestamp,
    /// `DATE`.
    Date,
}

impl ColumnKind {
    /// The DuckDB type of the column.
    #[must_use]
    pub const fn sql_type(self) -> SqlText {
        match self {
            Self::Varchar | Self::Json => sql!("VARCHAR"),
            Self::BigInt => sql!("BIGINT"),
            Self::Integer => sql!("INTEGER"),
            Self::Double => sql!("DOUBLE"),
            Self::Timestamp => sql!("TIMESTAMP"),
            Self::Date => sql!("DATE"),
        }
    }
}

/// One table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    /// Its name.
    pub name: &'static str,
    /// The column that no two of its rows share, when it has one.
    pub key: Option<&'static str>,
    /// Its columns, in order.
    pub columns: &'static [Column],
}

impl Table {
    /// Whether the table has a `run_id` column.
    #[must_use]
    pub fn has_run_id(&self) -> bool {
        self.columns.iter().any(|column| column.name == "run_id")
    }
}

const fn col(name: &'static str, kind: ColumnKind) -> Column {
    Column {
        name,
        kind,
        nullable: false,
    }
}

const fn opt(name: &'static str, kind: ColumnKind) -> Column {
    Column {
        name,
        kind,
        nullable: true,
    }
}

const V: ColumnKind = ColumnKind::Varchar;
const B: ColumnKind = ColumnKind::BigInt;
const T: ColumnKind = ColumnKind::Timestamp;

/// The table `runs`.
pub const RUNS: Table = Table {
    name: "runs",
    key: None,
    columns: &[
        col("run_id", V),
        col("command", V),
        col("environment", V),
        opt("actor_id", V),
        opt("actor_kind", V),
        col("started_at", T),
        opt("finished_at", T),
        opt("duration_ms", B),
        col("status", V),
        opt("exit_code", ColumnKind::Integer),
        opt("manifest_id", V),
    ],
};

/// The table `incidents`.
pub const INCIDENTS: Table = Table {
    name: "incidents",
    key: None,
    columns: &[
        col("incident_id", V),
        col("run_id", V),
        col("code", V),
        col("cause", V),
        col("affected_tables", ColumnKind::Json),
        opt("owner", V),
        col("state", V),
        col("opened_at", T),
        opt("resolved_at", T),
        opt("environment", V),
    ],
};

/// The table `alerts`.
pub const ALERTS: Table = Table {
    name: "alerts",
    key: None,
    columns: &[
        col("alert_id", V),
        col("run_id", V),
        col("kind", V),
        opt("model", V),
        col("message", V),
        col("recipients", ColumnKind::Json),
        col("opened_at", T),
        opt("resolved_at", T),
        opt("environment", V),
    ],
};

/// The table `daily_summary`.
pub const DAILY_SUMMARY: Table = Table {
    name: "daily_summary",
    key: None,
    columns: &[
        col("day", ColumnKind::Date),
        col("model", V),
        col("runs", B),
        col("succeeded", B),
        col("duration_ms", B),
        col("rows", B),
        col("tests_passed", B),
        col("tests_warned", B),
        col("tests_failed", B),
    ],
};

/// The table `contract`.
pub const CONTRACT_TABLE: Table = Table {
    name: "contract",
    key: Some("contract"),
    columns: &[col("contract", V), col("version", V)],
};

/// The table `journal`: the lines of the journals of the runs that ended, without the rows of the
/// tables of the company (MG-REQ-0536.2, MG-REQ-0536.3).
pub const JOURNAL: Table = Table {
    name: "journal",
    key: None,
    columns: &[col("run_id", V), col("line_number", B), col("line", V)],
};

/// The table `reports`: the report of each run (MG-REQ-1106.1).
pub const REPORTS: Table = Table {
    name: "reports",
    key: Some("run_id"),
    columns: &[
        col("run_id", V),
        col("environment", V),
        col("report", ColumnKind::Json),
    ],
};

/// The table `schedule`: the state of the schedule of each environment (MG-REQ-0749).
pub const SCHEDULE: Table = Table {
    name: "schedule",
    key: Some("environment"),
    columns: &[col("environment", V), col("state", ColumnKind::Json)],
};

/// The table `audit_log`: the lines of the audit log, which never expire (MG-REQ-1054).
pub const AUDIT_LOG: Table = Table {
    name: "audit_log",
    key: Some("line_number"),
    columns: &[col("line_number", B), col("line", V)],
};

/// Every table, in the order of the contract.
pub const TABLES: [Table; 14] = [
    RUNS,
    Table {
        name: "steps",
        key: None,
        columns: &[
            col("run_id", V),
            col("step_id", V),
            col("model", V),
            col("engine", V),
            col("status", V),
            opt("rows", B),
            opt("bytes", B),
            opt("duration_ms", B),
            opt("peak_memory_bytes", B),
            opt("spill_bytes", B),
            col("started_at", T),
            opt("finished_at", T),
        ],
    },
    Table {
        name: "quality",
        key: None,
        columns: &[
            col("run_id", V),
            col("model", V),
            col("test", V),
            col("kind", V),
            col("status", V),
            opt("failing_rows", B),
            opt("measured", B),
            col("recorded_at", T),
        ],
    },
    Table {
        name: "profiles",
        key: None,
        columns: &[
            col("run_id", V),
            col("model", V),
            col("column_name", V),
            col("scope", V),
            col("row_count", B),
            col("null_count", B),
            col("null_ratio", ColumnKind::Double),
            col("distinct_count", B),
            opt("min_value", V),
            opt("max_value", V),
            col("recorded_at", T),
        ],
    },
    Table {
        name: "lineage",
        key: None,
        columns: &[
            col("run_id", V),
            col("model", V),
            opt("column_name", V),
            col("input_table", V),
            opt("input_column", V),
            col("recorded_at", T),
        ],
    },
    ALERTS,
    INCIDENTS,
    Table {
        name: "loads",
        key: None,
        columns: &[
            col("run_id", V),
            col("source", V),
            col("table_name", V),
            col("mode", V),
            opt("rows", B),
            opt("watermark", V),
            col("status", V),
            col("started_at", T),
            opt("finished_at", T),
        ],
    },
    DAILY_SUMMARY,
    JOURNAL,
    REPORTS,
    SCHEDULE,
    AUDIT_LOG,
    CONTRACT_TABLE,
];

/// The table named `name`, or `None`.
#[must_use]
pub fn table(name: &str) -> Option<&'static Table> {
    TABLES.iter().find(|table| table.name == name)
}

/// The `CREATE TABLE IF NOT EXISTS` statement of `table`, whose qualified name is `name`.
#[must_use]
pub fn create_statement(table: &Table, name: &SqlText) -> SqlText {
    let columns = table.columns.iter().map(|column| {
        let rule = if table.key == Some(column.name) {
            sql!(" NOT NULL PRIMARY KEY")
        } else if column.nullable {
            sql!("")
        } else {
            sql!(" NOT NULL")
        };
        sql!(
            "{name} {kind}{rule}",
            name = quote_identifier(column.name),
            kind = column.kind.sql_type(),
            rule
        )
    });
    sql!(
        "CREATE TABLE IF NOT EXISTS {name} ({columns})",
        name,
        columns = SqlText::join(columns, &sql!(", "))
    )
}

/// The `CREATE VIEW` statement of `table`, whose qualified name is `name`: its rows with the types
/// of the contract, which SQLite does not keep.
#[must_use]
pub(crate) fn view_statement(table: &Table, name: &SqlText) -> SqlText {
    let columns = table.columns.iter().map(|column| {
        sql!(
            "CAST({column} AS {kind}) AS {column}",
            column = quote_identifier(column.name),
            kind = column.kind.sql_type()
        )
    });
    sql!(
        "CREATE OR REPLACE TEMP VIEW {view} AS SELECT {columns} FROM {name}",
        view = quote_identifier(table.name),
        columns = SqlText::join(columns, &sql!(", ")),
        name
    )
}
