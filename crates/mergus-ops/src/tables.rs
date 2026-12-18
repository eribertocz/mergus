//! The ops tables of the contract `mergus_ops` 1.1.0: their columns, types and nullability,
//! in order (MG-REQ-0275).

use mergus_ports::quote_identifier;

/// The name of the ops contract (MG-REQ-0278.2).
pub const CONTRACT: &str = "mergus_ops";

/// The version of the ops contract (MG-REQ-0278.2).
pub const CONTRACT_VERSION: &str = "1.1.0";

/// The schema of the ops tables.
pub const SCHEMA: &str = "ops";

/// One column of an ops table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    /// Its name.
    pub name: &'static str,
    /// Its type, as the contract writes it: a DuckDB type, or `JSON` for the text of a JSON
    /// value stored as `VARCHAR`.
    pub kind: &'static str,
    /// Whether it may be null.
    pub nullable: bool,
}

impl Column {
    /// The DuckDB type of the column.
    #[must_use]
    pub fn sql_type(&self) -> &'static str {
        if self.kind == "JSON" {
            "VARCHAR"
        } else {
            self.kind
        }
    }
}

/// One ops table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    /// Its name inside the schema `ops`.
    pub name: &'static str,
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

const fn col(name: &'static str, kind: &'static str) -> Column {
    Column {
        name,
        kind,
        nullable: false,
    }
}

const fn opt(name: &'static str, kind: &'static str) -> Column {
    Column {
        name,
        kind,
        nullable: true,
    }
}

const V: &str = "VARCHAR";
const B: &str = "BIGINT";
const T: &str = "TIMESTAMP";

/// `ops.runs`.
pub const RUNS: Table = Table {
    name: "runs",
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
        opt("exit_code", "INTEGER"),
        opt("manifest_id", V),
    ],
};

/// `ops.incidents`.
pub const INCIDENTS: Table = Table {
    name: "incidents",
    columns: &[
        col("incident_id", V),
        col("run_id", V),
        col("code", V),
        col("cause", V),
        col("affected_tables", "JSON"),
        opt("owner", V),
        col("state", V),
        col("opened_at", T),
        opt("resolved_at", T),
        opt("environment", V),
    ],
};

/// `ops.alerts`.
pub const ALERTS: Table = Table {
    name: "alerts",
    columns: &[
        col("alert_id", V),
        col("run_id", V),
        col("kind", V),
        opt("model", V),
        col("message", V),
        col("recipients", "JSON"),
        col("opened_at", T),
        opt("resolved_at", T),
        opt("environment", V),
    ],
};

/// `ops.daily_summary`.
pub const DAILY_SUMMARY: Table = Table {
    name: "daily_summary",
    columns: &[
        col("day", "DATE"),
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

/// `ops.contract`.
pub const CONTRACT_TABLE: Table = Table {
    name: "contract",
    columns: &[col("contract", V), col("version", V)],
};

/// Every ops table, in the order of the contract.
pub const TABLES: [Table; 11] = [
    RUNS,
    Table {
        name: "steps",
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
        columns: &[
            col("run_id", V),
            col("model", V),
            col("column_name", V),
            col("scope", V),
            col("row_count", B),
            col("null_count", B),
            col("null_ratio", "DOUBLE"),
            col("distinct_count", B),
            opt("min_value", V),
            opt("max_value", V),
            col("recorded_at", T),
        ],
    },
    Table {
        name: "lineage",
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
    Table {
        name: "failing_rows",
        columns: &[
            col("run_id", V),
            col("model", V),
            col("test", V),
            col("row_number", "INTEGER"),
            col("row", "JSON"),
            col("recorded_at", T),
        ],
    },
    DAILY_SUMMARY,
    CONTRACT_TABLE,
];

/// The table named `name`, or `None`.
#[must_use]
pub fn table(name: &str) -> Option<&'static Table> {
    TABLES.iter().find(|table| table.name == name)
}

/// The quoted name of `table`, which a connection of `OpsStore` finds in its schema `ops`.
#[must_use]
pub fn qualified(table: &Table) -> String {
    quote_identifier(table.name)
}

/// The `CREATE TABLE IF NOT EXISTS` statement of `table` in the schema `ops`.
#[must_use]
pub fn create_statement(table: &Table) -> String {
    let columns = table
        .columns
        .iter()
        .map(|column| {
            let null = if column.nullable { "" } else { " NOT NULL" };
            format!(
                "{} {}{null}",
                quote_identifier(column.name),
                column.sql_type()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let name = qualified(table);
    // sql: identifiers quoted by quote_identifier
    format!("CREATE TABLE IF NOT EXISTS {name} ({columns})")
}
