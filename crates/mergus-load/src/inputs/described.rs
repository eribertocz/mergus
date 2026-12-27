//! The columns the models see of each raw table the plan reads, before anything is loaded:
//! a database table's from its source, a file table's from its files (MG-REQ-0704).

use mergus_contracts::Text;
use std::collections::BTreeMap;
use std::path::Path;

use mergus_plan::StepFailure;
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeAccess, PortError, ResultColumn, SqlValue,
    quote_identifier, sql,
};
use mergus_project::Source;
use mergus_security::PiiKey;
use mergus_source::{AttachedSource, DeclaredTable, RawNames, source_columns};

use super::load::RunStores;
use super::planned::{Item, file_location};
use super::{InputError, InputPorts};
use crate::file_describe::file_columns;
use crate::file_rows::FILE_COLUMNS;
use crate::raw_rows::METADATA;
use crate::{FileLoad, FilePorts, SqlCatalog, Stores};

/// The DuckDB types of the metadata columns of a raw table, in the order of
/// [`METADATA`] (MG-REQ-0512).
const METADATA_TYPES: [&str; 4] = [
    "VARCHAR",
    "TIMESTAMP WITH TIME ZONE",
    "BOOLEAN",
    "TIMESTAMP WITH TIME ZONE",
];

/// The DuckDB types of `_source_file` and `_source_row`, the columns of a file table after
/// its source columns (MG-REQ-0457).
const FILE_TYPES: [&str; 2] = ["VARCHAR", "BIGINT"];

/// The columns of the table of `item` in `attached`, with the metadata columns when `raw`,
/// which a run writes with the pseudonym key `key`.
pub(super) fn described(
    attached: &mut AttachedSource,
    item: &Item<'_>,
    raw: bool,
    key: Option<&PiiKey>,
) -> Result<Vec<ResultColumn>, InputError> {
    let Item::Table { source, table, .. } = item else {
        return Ok(Vec::new());
    };
    let found = source_columns(attached, table).map_err(|error| {
        InputError::Source(StepFailure {
            name: item.table(),
            code: error.code(),
            message: Text::verbatim(error.to_string()),
        })
    })?;
    let mut columns: Vec<ResultColumn> = found
        .into_iter()
        .map(|column| ResultColumn {
            name: column.name,
            data_type: column.data_type,
        })
        .collect();
    if raw {
        // MG-REQ-1031.3: raw holds no blocked column, and pseudonyms as `VARCHAR`.
        columns = numbered(crate::pii::raw_columns(source, &table.name, columns, key));
        columns.extend(typed(&METADATA, &METADATA_TYPES));
    }
    Ok(columns)
}

/// `columns`, each under its raw name: a name equal to an earlier one but for letter case is
/// numbered as its load numbers it (MG-REQ-0408).
fn numbered(columns: Vec<ResultColumn>) -> Vec<ResultColumn> {
    let read: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
    let assigned = RawNames::new(Vec::new(), &[]).assign("", &read, &BTreeMap::new());
    columns
        .into_iter()
        .zip(assigned)
        .map(|(column, assigned)| ResultColumn {
            name: assigned.column.raw,
            data_type: column.data_type,
        })
        .collect()
}

/// Each of `names` with the type of the same position in `types`.
fn typed(names: &[&str], types: &[&str]) -> Vec<ResultColumn> {
    names
        .iter()
        .zip(types)
        .map(|(name, data_type)| ResultColumn {
            name: (*name).to_owned(),
            data_type: (*data_type).to_owned(),
        })
        .collect()
}

/// The columns of the raw tables of `table`, of the `files` source `source`, once loaded:
/// its source columns as its load names and types them, then `_source_file`, `_source_row`
/// and the metadata columns; nothing is loaded.
pub(super) fn described_files(
    ports: &InputPorts<'_>,
    root: &Path,
    stores: &mut RunStores<'_>,
    (source, table): (&Source, &DeclaredTable),
) -> Result<Vec<ResultColumn>, InputError> {
    let location = file_location(source).unwrap_or_default();
    let directory = root.join(location);
    let load = FileLoad {
        source,
        table,
        location,
        directory: &directory,
        projection: None,
        raw_version: stores.raw_version.clone(),
        ops_version: stores.ops.version(),
        pii_key: stores.pii_key.as_ref(),
    };
    let found = Stores {
        raw: stores.raw.as_mut(),
        ops: &mut stores.ops,
        clock: ports.clock,
        random: ports.random,
        cancel: None,
        witness: stores.witness,
    };
    let file_ports = FilePorts {
        fs: ports.files,
        database: ports.database,
    };
    let types = file_columns(&found, file_ports, &load).map_err(|error| {
        InputError::Source(StepFailure {
            name: table.raw(&source.name).current.to_lowercase(),
            code: error.code(),
            message: Text::verbatim(error.to_string()),
        })
    })?;
    let mut columns: Vec<ResultColumn> = types
        .into_iter()
        .map(|(name, data_type)| ResultColumn { name, data_type })
        .collect();
    columns.extend(typed(&FILE_COLUMNS, &FILE_TYPES));
    columns.extend(typed(&METADATA, &METADATA_TYPES));
    Ok(columns)
}

/// The columns of each of `tables`, lowercase names `raw.<table>`, that the raw catalog `raw`
/// holds: a table never loaded is left out.
pub(super) fn raw_columns(
    database: &dyn Database,
    raw: &SqlCatalog,
    tables: &[String],
) -> Result<BTreeMap<String, Vec<ResultColumn>>, PortError> {
    let mut session = database.connect(&DatabaseLocation::InMemory)?;
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    session.attach_ducklake_encrypted(&raw.catalog, &access)?;
    let alias = &raw.catalog.alias;
    let mut found = BTreeMap::new();
    for table in tables {
        let name = table
            .split_once('.')
            .map_or(table.as_str(), |(_, name)| name);
        let held = session.query_arrow(
            &sql!(
                "SELECT 1 FROM information_schema.tables \
             WHERE table_catalog = ? AND table_schema = 'main' AND lower(table_name) = ?"
            ),
            &[
                SqlValue::Text(alias.clone()),
                SqlValue::Text(name.to_owned()),
            ],
        )?;
        if held.iter().all(|batch| batch.num_rows() == 0) {
            continue;
        }
        let (alias, name) = (quote_identifier(alias), quote_identifier(name));
        let query = sql!("SELECT * FROM {alias}.main.{name}", alias, name);
        found.insert(table.clone(), session.describe(&query, &[])?);
    }
    Ok(found)
}
