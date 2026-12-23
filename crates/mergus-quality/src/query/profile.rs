//! The profile of every column of a gold table, over the rows its tests read (MG-REQ-0818).

use mergus_ports::{SqlText, quote_identifier, quote_qualified, sql};

use super::measure::column_of;
use super::{QualityQuery, Scope, changed};

/// One column to profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileColumn<'a> {
    /// Its name.
    pub name: &'a str,
    /// Whether its minimum and maximum are stored: its type has them, and it is not
    /// labelled `pii` or `pseudonymized` (MG-REQ-0818.3).
    pub min_max: bool,
}

/// Whether a column of the DuckDB type `duckdb_type`, as `information_schema.columns`
/// spells it, gets a minimum and a maximum: numeric, boolean, text, date, time and
/// timestamp types (MG-REQ-0818.3).
#[must_use]
pub fn has_min_max(duckdb_type: &str) -> bool {
    const TYPES: [&str; 18] = [
        "TINYINT",
        "SMALLINT",
        "INTEGER",
        "BIGINT",
        "HUGEINT",
        "UTINYINT",
        "USMALLINT",
        "UINTEGER",
        "UBIGINT",
        "UHUGEINT",
        "FLOAT",
        "DOUBLE",
        "BOOLEAN",
        "VARCHAR",
        "DATE",
        "TIME",
        "TIME WITH TIME ZONE",
        "TIMESTAMP",
    ];
    let upper = duckdb_type.trim().to_uppercase();
    TYPES.contains(&upper.as_str())
        || upper.starts_with("DECIMAL(")
        || upper.starts_with("TIMESTAMP")
}

/// The `scope` of a profile over the rows `scope` reads: `periods` when they are only the
/// periods the run computed, `full` otherwise (MG-REQ-0818.1).
#[must_use]
pub fn profile_scope(scope: &Scope) -> &'static str {
    match scope {
        Scope::Full => "full",
        Scope::Changed { .. } => "periods",
    }
}

/// Compiles the one-row profile of the table `name` over the rows of `scope`. Its columns
/// are the `BIGINT` `row_count`, then for each column of `columns` in order, numbered `n`
/// from 1: the `BIGINT` `null_count_<n>` and `distinct_count_<n>` (DuckDB's
/// `approx_count_distinct`), and the `VARCHAR` `min_<n>` and `max_<n>`, DuckDB's `min` and
/// `max` cast to `VARCHAR`, null when the column gets none (MG-REQ-0818.2, MG-REQ-0818.3).
#[must_use]
pub fn compile_profile(
    name: &[String],
    columns: &[ProfileColumn<'_>],
    scope: &Scope,
) -> QualityQuery {
    let mut select = vec![sql!("count(*) AS \"row_count\"")];
    let mut names = vec!["row_count".to_owned()];
    for (index, column) in (1..).zip(columns) {
        let value = column_of(column.name);
        let name = |part: &str| quote_identifier(&format!("{part}_{index}"));
        select.push(sql!(
            "count(*) - count({value}) AS {name}",
            value,
            name = name("null_count")
        ));
        select.push(sql!(
            "approx_count_distinct({value}) AS {name}",
            value,
            name = name("distinct_count")
        ));
        for (bound, part) in [(sql!("min"), "min"), (sql!("max"), "max")] {
            let text = if column.min_max {
                sql!("CAST({bound}({value}) AS VARCHAR)", bound, value)
            } else {
                sql!("CAST(NULL AS VARCHAR)")
            };
            select.push(sql!("{text} AS {name}", text, name = name(part)));
        }
        names.extend(
            ["null_count", "distinct_count", "min", "max"].map(|part| format!("{part}_{index}")),
        );
    }
    let (changed, parameters) = changed(scope);
    let sql = sql!(
        "SELECT {select} FROM (SELECT *, {changed} AS __mergus_changed FROM {name}) AS t \
         WHERE t.__mergus_changed",
        select = SqlText::join(select, &sql!(", ")),
        changed,
        name = quote_qualified(name)
    );
    QualityQuery {
        sql,
        parameters,
        columns: names,
    }
}
