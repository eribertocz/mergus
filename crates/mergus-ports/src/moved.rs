//! A DuckLake store whose folder was moved or copied (MG-REQ-0530): its catalog remembers the
//! folder its data had, and its data is the one beside it today.

use std::path::Path;

use arrow::array::{Array, AsArray};

use crate::{
    DatabaseConnection, DuckLakeCatalog, Extension, FileSystem, PortError, SqlText, SqlValue,
    message, quote_identifier, sql,
};

/// The prefix DuckLake gives the alias of the metadata of the catalog it attaches.
const METADATA_PREFIX: &str = "__ducklake_metadata_";

/// The words of DuckLake's refusal of a data path other than the one the catalog remembers.
const OTHER_PATH: &str = "does not match existing data path in the catalog \"";

/// The catalog file of each profile and the folder of the data, under the `location` of a zone
/// (MG-REQ-0521).
const CATALOGS: [(&str, &str); 2] = [("", "catalog.ducklake"), ("sqlite:", "catalog.sqlite")];
const DATA: &str = "data";

impl DuckLakeCatalog {
    /// Whether its data is where the `location` of its zone gives it: the catalog file and the
    /// folder `data` of a `local` or `shared` profile, side by side (MG-REQ-0530.1). The place
    /// of the data is then the one of today. A catalog that `catalog` or `data_path` puts
    /// elsewhere, and one of a `cloud` profile, keep the place they remember (MG-REQ-0530.6).
    #[must_use]
    pub fn moves_with_its_data(&self) -> bool {
        CATALOGS.iter().any(|(kind, name)| {
            self.metadata.strip_prefix(kind).is_some_and(|file| {
                let file = Path::new(file);
                file.file_name().is_some_and(|found| found == *name)
                    && file.with_file_name(DATA) == Path::new(&self.data_path)
            })
        })
    }

    /// The options of an `ATTACH` that give the data of this catalog its place, bound to
    /// [`DuckLakeCatalog::data_path`].
    #[must_use]
    pub fn placed(&self) -> SqlText {
        if self.moves_with_its_data() {
            sql!("DATA_PATH ?, OVERRIDE_DATA_PATH true")
        } else {
            sql!("DATA_PATH ?")
        }
    }
}

/// The failure of an `ATTACH` of `catalog` that the database gives as `error`: one that names
/// both places when the catalog remembers another one (MG-REQ-0530.6).
#[must_use]
pub fn placed_elsewhere(catalog: &DuckLakeCatalog, error: PortError) -> PortError {
    let said = error.message();
    let remembered = said.verbatim().find_map(|text| {
        let (_, rest) = text.split_once(OTHER_PATH)?;
        rest.split_once('"')
    });
    match remembered {
        Some((remembered, _)) => PortError::OtherDataPath {
            remembered: remembered.to_owned(),
            given: catalog.data_path.clone(),
        },
        None => error,
    }
}

/// Makes `catalog`, attached read-write to `connection`, name the place its data has today when
/// it remembers another one (MG-REQ-0530.2), once every data file of its current version is found
/// there. One that did not move is left as it is.
///
/// # Errors
///
/// Fails with [`PortError::MovedWithoutData`] when a data file is missing, and as the database
/// does when its metadata cannot be read or written; nothing is changed then.
pub fn name_new_place(
    connection: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    catalog: &DuckLakeCatalog,
) -> Result<(), PortError> {
    if place_of(connection, catalog)? != Place::Elsewhere {
        return Ok(());
    }
    check_files(connection, files, catalog)?;
    let metadata = metadata(catalog);
    let update = sql!(
        "UPDATE {metadata}.ducklake_metadata SET value = ? WHERE key = 'data_path'",
        metadata
    );
    let place = [SqlValue::Text(with_slash(&catalog.data_path))];
    connection.execute(&update, &place).map(|_| ())
}

/// Checks, on `connection`, that `catalog` can be used where it is: a store that moved has every
/// data file of its current version there (MG-REQ-0530.3), and one that cannot move is where its
/// catalog remembers it (MG-REQ-0530.6). The catalog is attached read-only: nothing is written.
///
/// # Errors
///
/// Fails with [`PortError::MovedWithoutData`] or [`PortError::OtherDataPath`] when it cannot, and
/// as the database does when the catalog cannot be read.
pub fn check_place(
    connection: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    catalog: &DuckLakeCatalog,
) -> Result<(), PortError> {
    connection.load_extension(Extension::DuckLake)?;
    let (alias, placed) = (quote_identifier(&catalog.alias), catalog.placed());
    let attach = sql!("ATTACH ? AS {alias} ({placed}, READ_ONLY)", alias, placed);
    let params = [
        SqlValue::Text(["ducklake:", catalog.metadata.as_str()].concat()),
        SqlValue::Text(catalog.data_path.clone()),
    ];
    connection
        .execute(&attach, &params)
        .map_err(|error| placed_elsewhere(catalog, error))?;
    let checked = place_of(connection, catalog).and_then(|place| match place {
        Place::Here => Ok(()),
        Place::Elsewhere | Place::Relative => check_files(connection, files, catalog),
    });
    connection.execute(&sql!("DETACH {alias}", alias), &[])?;
    checked
}

/// The place a catalog remembers for its data, beside the one the data has today.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The same one, or one that cannot move.
    Here,
    /// Another one: the store was moved.
    Elsewhere,
    /// The same one, from the folder of the project: whether both moved cannot be told.
    Relative,
}

/// The place `catalog`, attached to `connection`, remembers for its data.
fn place_of(
    connection: &mut dyn DatabaseConnection,
    catalog: &DuckLakeCatalog,
) -> Result<Place, PortError> {
    if !catalog.moves_with_its_data() {
        return Ok(Place::Here);
    }
    let metadata = metadata(catalog);
    let remembered = sql!(
        "SELECT value FROM {metadata}.ducklake_metadata WHERE key = 'data_path'",
        metadata
    );
    let remembered = texts(connection, &remembered, &[])?;
    let here = Path::new(&catalog.data_path);
    Ok(if remembered.iter().any(|path| Path::new(path) != here) {
        Place::Elsewhere
    } else if here.is_relative() {
        Place::Relative
    } else {
        Place::Here
    })
}

/// Checks that every data file of the current version of `catalog`, attached to `connection`, is
/// in the place its data has today (MG-REQ-0530.3).
fn check_files(
    connection: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    catalog: &DuckLakeCatalog,
) -> Result<(), PortError> {
    let metadata = metadata(catalog);
    let here = Path::new(&catalog.data_path);
    let place = SqlValue::Text(with_slash(&catalog.data_path));
    for file in texts(connection, &current_files(&metadata), &[place])? {
        let path = Path::new(&file);
        if !path.starts_with(here) || !files.exists(path)? {
            return Err(PortError::MovedWithoutData {
                file,
                folder: catalog.data_path.clone(),
            });
        }
    }
    Ok(())
}

/// The path of each data file and delete file of the current version of the catalog whose
/// metadata is `metadata`, when its data is in the folder bound: each path is relative to the
/// one before it, unless its catalog says otherwise.
fn current_files(metadata: &SqlText) -> SqlText {
    sql!(
        "SELECT CASE WHEN f.path_is_relative THEN CASE WHEN t.path_is_relative THEN \
         CASE WHEN s.path_is_relative THEN ? ELSE '' END || s.path ELSE '' END || t.path \
         ELSE '' END || f.path AS path FROM (\
         SELECT table_id, path, path_is_relative FROM {metadata}.ducklake_data_file \
         WHERE end_snapshot IS NULL UNION ALL \
         SELECT table_id, path, path_is_relative FROM {metadata}.ducklake_delete_file \
         WHERE end_snapshot IS NULL) AS f \
         JOIN {metadata}.ducklake_table AS t ON t.table_id = f.table_id \
         AND t.end_snapshot IS NULL \
         JOIN {metadata}.ducklake_schema AS s ON s.schema_id = t.schema_id \
         AND s.end_snapshot IS NULL ORDER BY path",
        metadata
    )
}

/// The metadata of `catalog`, quoted, as DuckLake attaches it.
fn metadata(catalog: &DuckLakeCatalog) -> SqlText {
    quote_identifier(&[METADATA_PREFIX, catalog.alias.as_str()].concat())
}

/// `path`, which a relative path can follow.
fn with_slash(path: &str) -> String {
    let slash = if path.ends_with('/') { "" } else { "/" };
    [path, slash].concat()
}

/// The texts of the first column that `query` gives.
fn texts(
    connection: &mut dyn DatabaseConnection,
    query: &SqlText,
    params: &[SqlValue],
) -> Result<Vec<String>, PortError> {
    let mut found = Vec::new();
    for batch in connection.query_arrow(query, params)? {
        let column = batch
            .column(0)
            .as_string_opt::<i32>()
            .ok_or_else(|| PortError::Failed(message!("ports-metadata-not-text")))?;
        let rows = (0..column.len()).filter(|row| !column.is_null(*row));
        found.extend(rows.map(|row| column.value(row).to_owned()));
    }
    Ok(found)
}
