//! The checks of a segment before it reads or writes a row: declared schemas DuckDB can hold
//! exactly, and described columns of the declared types (MG-REQ-0180).

use mergus_contracts::{Text, text};
use std::collections::{BTreeMap, BTreeSet};

use arrow::array::AsArray;
use arrow::datatypes::Field;
use mergus_ports::types;
use mergus_ports::{DatabaseConnection, SqlText};

use crate::exact::{duckdb_type, unrepresentable};
use crate::{EngineError, Table};

/// Checks that every column of `table` has a DuckDB type that holds it exactly, and that no
/// two columns share a name.
pub(crate) fn declared(table: &Table) -> Result<(), EngineError> {
    let mut names = BTreeSet::new();
    for field in table.schema.fields() {
        duckdb_type(field).map_err(|reason| unrepresentable(&table.name, field.name(), reason))?;
        if !names.insert(field.name()) {
            let reason = text!("engine-duckdb-declared-twice");
            return Err(unrepresentable(&table.name, field.name(), reason));
        }
    }
    Ok(())
}

/// Checks that the statement `describe`, a `DESCRIBE`, gives every declared column of `table` in
/// the DuckDB type of its declared type, or, with `widen`, in a type every value of which the
/// declared type holds exactly ([`widens`]); the rows are then converted, value by value, when
/// they are read. `source` names what is described in errors, such as "the Parquet file".
pub(crate) fn described(
    session: &mut dyn DatabaseConnection,
    describe: &SqlText,
    table: &Table,
    (source, widen): (Text, bool),
) -> Result<(), EngineError> {
    let mut found = BTreeMap::new();
    for batch in &session.query_arrow(describe, &[])? {
        let text = |name: &str| batch.column_by_name(name)?.as_string_opt::<i32>().cloned();
        let (Some(names), Some(types)) = (text("column_name"), text("column_type")) else {
            let reason = text!("engine-duckdb-not-described", source);
            return Err(unrepresentable(&table.name, "", reason));
        };
        for (name, data_type) in names.iter().zip(types.iter()) {
            let (name, data_type) = (name.unwrap_or_default(), data_type.unwrap_or_default());
            found.insert(name.to_owned(), data_type.to_owned());
        }
    }
    for field in table.schema.fields() {
        let declared = duckdb_type(field)
            .map_err(|reason| unrepresentable(&table.name, field.name(), reason))?;
        let reason = match found.get(field.name()) {
            Some(actual) if same_type(actual, field) => continue,
            Some(actual) if widen && widens(actual, declared.as_str()) => continue,
            Some(actual) => text!(
                "engine-duckdb-holds-other",
                source,
                actual,
                declared = declared.as_str()
            ),
            None => text!("engine-duckdb-no-such-column", source),
        };
        return Err(unrepresentable(&table.name, field.name(), reason));
    }
    Ok(())
}

/// Whether `actual`, a DuckDB type as it describes it, is the one that holds `field`: DuckDB
/// quotes the names of a struct only when they need it.
fn same_type(actual: &str, field: &Field) -> bool {
    let held = types::field(field.name(), actual);
    held.is_some_and(|held| types::duckdb_type(&held) == types::duckdb_type(field))
}

/// Returns whether every value of the DuckDB type `actual` is held exactly by the DuckDB type
/// `declared`: an integer by a wider integer (an unsigned one by a strictly wider signed one),
/// `FLOAT` by `DOUBLE`, and `DECIMAL(p,s)` by `DECIMAL(p',s)` with `p' >= p`. Any other pair, a narrowing or a change of scale among them, does not widen.
pub(crate) fn widens(actual: &str, declared: &str) -> bool {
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
