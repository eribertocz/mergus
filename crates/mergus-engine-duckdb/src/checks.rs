//! The checks of a segment before it reads or writes a row: declared schemas DuckDB can hold
//! exactly, and described columns of the declared types (MG-REQ-0180).

use mergus_contracts::{Text, text};
use std::collections::{BTreeMap, BTreeSet};

use arrow::array::AsArray;
use mergus_ports::types::{self, Carried};
use mergus_ports::{DatabaseConnection, SqlText, SqlValue};

use crate::exact::{duckdb_type, unrepresentable};
use crate::stored::declared_names;
use crate::{EngineError, Table};

/// Checks that every column of `table` has a DuckDB type that holds it exactly, and that no
/// two columns share a name.
pub(crate) fn declared(table: &Table) -> Result<(), EngineError> {
    let mut names = BTreeSet::new();
    for field in table.schema.fields() {
        duckdb_type(field.data_type())
            .map_err(|reason| unrepresentable(&table.name, field.name(), reason))?;
        if !names.insert(field.name()) {
            let reason = text!("engine-duckdb-declared-twice");
            return Err(unrepresentable(&table.name, field.name(), reason));
        }
    }
    Ok(())
}

/// Checks that the statement `describe`, a `DESCRIBE` run with `params`, gives every declared
/// column of `table` in the DuckDB type of its declared type, or, with `widen`, in a type
/// every value of which the declared type holds exactly ([`widens`]); the rows are then
/// converted, value by value, when they are read. Columns described with two names equal
/// letter case aside, as many as the declared ones, are taken in order under the declared
/// names (MG-REQ-0639). `source` names what is described in errors, such as "the Parquet
/// file". Returns the DuckDB type of each column, by its declared name.
pub(crate) fn described(
    session: &mut dyn DatabaseConnection,
    describe: &SqlText,
    params: &[SqlValue],
    table: &Table,
    (source, widen): (Text, bool),
) -> Result<BTreeMap<String, String>, EngineError> {
    let mut found = Vec::new();
    for batch in &session.query_arrow(describe, params)? {
        let text = |name: &str| batch.column_by_name(name)?.as_string_opt::<i32>().cloned();
        let (Some(names), Some(types)) = (text("column_name"), text("column_type")) else {
            let reason = text!("engine-duckdb-not-described", source);
            return Err(unrepresentable(&table.name, "", reason));
        };
        for (name, data_type) in names.iter().zip(types.iter()) {
            let (name, data_type) = (name.unwrap_or_default(), data_type.unwrap_or_default());
            found.push((name.to_owned(), data_type.to_owned()));
        }
    }
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    if let Some(declared) = declared_names(&names, &table.schema) {
        for ((name, _), stored) in found.iter_mut().zip(declared) {
            *name = stored;
        }
    }
    for field in table.schema.fields() {
        let declared = duckdb_type(field.data_type())
            .map_err(|reason| unrepresentable(&table.name, field.name(), reason))?;
        let reason = match found.iter().find(|(name, _)| name == field.name()) {
            Some((_, actual)) if actual == declared.as_str() => continue,
            Some((_, actual)) if widen && widens(actual, declared.as_str()) => continue,
            Some((_, actual)) => text!(
                "engine-duckdb-holds-other",
                source,
                actual,
                declared = declared.as_str()
            ),
            None => text!("engine-duckdb-no-such-column", source),
        };
        return Err(unrepresentable(&table.name, field.name(), reason));
    }
    Ok(found.into_iter().collect())
}

/// Returns whether every value of the DuckDB type `actual` is held exactly by the DuckDB type
/// `declared`: an integer by a wider integer (an unsigned one by a strictly wider signed one),
/// `FLOAT` by `DOUBLE`, `DECIMAL(p,s)` by `DECIMAL(p',s)` with `p' >= p`, and a type a run
/// holds as another one by that one (MG-REQ-0604.2), its values checked when they are read.
/// Any other pair, a narrowing or a change of scale among them, does not widen.
pub(crate) fn widens(actual: &str, declared: &str) -> bool {
    if matches!(types::carried(actual), Carried::As(held) if held == declared) {
        return true;
    }
    if let (Some(from), Some(to)) = (integer(actual), integer(declared)) {
        return match (from, to) {
            ((false, from), (false, to)) | ((true, from), (true, to)) => to >= from,
            ((true, from), (false, to)) => to > from,
            ((false, _), (true, _)) => false,
        };
    }
    if let (Some((from_precision, from_scale)), Some((to_precision, to_scale))) =
        (decimal(actual), decimal(declared))
    {
        return from_scale == to_scale && to_precision >= from_precision;
    }
    actual == "FLOAT" && declared == "DOUBLE"
}

/// Returns whether the DuckDB integer type `name` is unsigned, and its width in bits.
fn integer(name: &str) -> Option<(bool, u8)> {
    let (unsigned, bits) = match name {
        "TINYINT" => (false, 8),
        "SMALLINT" => (false, 16),
        "INTEGER" => (false, 32),
        "BIGINT" => (false, 64),
        "UTINYINT" => (true, 8),
        "USMALLINT" => (true, 16),
        "UINTEGER" => (true, 32),
        "UBIGINT" => (true, 64),
        _ => return None,
    };
    Some((unsigned, bits))
}

/// Returns the precision and scale of the DuckDB type `DECIMAL(p,s)`.
fn decimal(name: &str) -> Option<(u8, u8)> {
    let (precision, scale) = name
        .strip_prefix("DECIMAL(")?
        .strip_suffix(')')?
        .split_once(',')?;
    Some((precision.trim().parse().ok()?, scale.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::widens;

    #[test]
    fn mg_req_0180_exact_widenings_are_accepted() {
        assert!(widens("INTEGER", "BIGINT"));
        assert!(widens("TINYINT", "SMALLINT"));
        assert!(widens("UINTEGER", "BIGINT"));
        assert!(widens("UINTEGER", "UBIGINT"));
        assert!(widens("DECIMAL(10,2)", "DECIMAL(14,2)"));
        assert!(widens("FLOAT", "DOUBLE"));
    }

    #[test]
    fn mg_req_0604_a_type_widens_to_the_one_a_run_holds_it_in() {
        assert!(widens("HUGEINT", "DECIMAL(38,0)"));
        assert!(widens("UHUGEINT", "DECIMAL(38,0)"));
        assert!(widens("UUID", "VARCHAR"));
        assert!(widens("JSON", "VARCHAR"));
        assert!(widens("ENUM('a', 'b')", "VARCHAR"));
        assert!(widens("\"NULL\"", "INTEGER"));
        assert!(!widens("HUGEINT", "BIGINT"));
        assert!(!widens("UUID", "BLOB"));
        assert!(!widens("INTEGER[]", "VARCHAR"));
    }

    #[test]
    fn mg_req_0180_narrowings_are_rejected() {
        assert!(!widens("BIGINT", "INTEGER"));
        assert!(!widens("UINTEGER", "INTEGER"));
        assert!(!widens("INTEGER", "UBIGINT"));
        assert!(!widens("DECIMAL(14,2)", "DECIMAL(10,2)"));
        assert!(!widens("DECIMAL(10,2)", "DECIMAL(14,3)"));
        assert!(!widens("DOUBLE", "FLOAT"));
        assert!(!widens("INTEGER", "DECIMAL(18,0)"));
        assert!(!widens("VARCHAR", "BIGINT"));
    }
}
