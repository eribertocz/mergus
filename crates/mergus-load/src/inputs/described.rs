//! The columns the models see of each raw table the plan reads: those the store holds, and those
//! of the source for a table with `raw = false` (MG-REQ-0704).

use std::collections::BTreeMap;

use mergus_adapter_ducklake::DuckLakeError;
use mergus_plan::StepFailure;
use mergus_ports::{Database, ResultColumn, SqlValue, quote_qualified, sql};
use mergus_source::{AttachedSource, DeclaredTable, source_columns};

use super::InputError;
use crate::store_open::{RAW, read_store};
use crate::{RawError, SqlCatalog};

/// The columns of `table` in `attached`, which the models read as `name`.
pub(super) fn described(
    attached: &mut AttachedSource,
    table: &DeclaredTable,
    name: &str,
) -> Result<Vec<ResultColumn>, InputError> {
    let found = source_columns(attached, table).map_err(|error| {
        InputError::Source(StepFailure {
            rule: None,
            name: name.to_owned(),
            code: error.code(),
            message: error.text(),
        })
    })?;
    let columns = found.into_iter().map(|column| ResultColumn {
        name: column.name,
        data_type: column.data_type,
    });
    Ok(columns.collect())
}

/// The columns of each of `tables`, lowercase names `raw.<table>`, that `store` holds: a table
/// never loaded is left out.
pub(super) fn raw_columns(
    database: &dyn Database,
    store: &SqlCatalog,
    tables: &[String],
) -> Result<BTreeMap<String, Vec<ResultColumn>>, RawError> {
    let port = |error| RawError::Storage(DuckLakeError::Port(error).into());
    let mut session = read_store(database, store)?;
    let alias = store.catalog.alias.as_str();
    let mut found = BTreeMap::new();
    for table in tables {
        let name = table.strip_prefix("raw.").unwrap_or(table);
        let query = sql!(
            "SELECT 1 FROM information_schema.tables \
             WHERE table_catalog = ? AND table_schema = ? AND lower(table_name) = ?"
        );
        let params = [alias, RAW, name].map(|text| SqlValue::Text(text.to_owned()));
        let held = session.query_arrow(&query, &params).map_err(port)?;
        if held.iter().all(|batch| batch.num_rows() == 0) {
            continue;
        }
        let target = quote_qualified(&[alias, RAW, name]);
        let query = sql!("SELECT * FROM {target}", target);
        found.insert(table.clone(), session.describe(&query, &[]).map_err(port)?);
    }
    Ok(found)
}
