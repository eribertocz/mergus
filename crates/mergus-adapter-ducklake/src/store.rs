//! The one store of a project (MG-REQ-0532): its DuckLake catalog, which every connection
//! attaches under one name.

use std::path::MAIN_SEPARATOR;

use mergus_adapter::AdapterError;
use mergus_ports::{DuckLakeCatalog, PortError, without_credentials};
use mergus_project::{Catalog, Warehouse};

/// The name every connection attaches the store as. No schema of the store and no source has
/// it, so that `gold.<table>` and `raw.<table>` name a table in every session.
pub const STORE: &str = "mergus_store";

/// The DuckLake catalog of `warehouse`. `connection` is the value of the secret of a catalog in
/// PostgreSQL, and is ignored for one in SQLite; `None` when it is needed and not given.
#[must_use]
pub fn store_catalog(warehouse: &Warehouse, connection: Option<&str>) -> Option<DuckLakeCatalog> {
    let metadata = match &warehouse.catalog {
        Catalog::Sqlite { file } => format!("sqlite:{}", file.display()),
        Catalog::Postgres { .. } => format!("postgres:{}", connection?),
    };
    // DuckLake names each file from the folder, in the form of this computer, and keeps the whole
    // path of one that does not begin with the text of the folder: the store could not move then.
    let end = if warehouse.in_object_store() {
        '/'
    } else {
        MAIN_SEPARATOR
    };
    let mut data_path = warehouse.data.display().to_string();
    if !data_path.ends_with(end) {
        data_path.push(end);
    }
    Some(DuckLakeCatalog {
        alias: STORE.to_owned(),
        metadata,
        data_path,
        encrypted: warehouse.encrypted,
        writer: None,
    })
}

/// The `location` of `catalog` in a manifest (MG-REQ-0254.8): `ducklake:sqlite:<file>`, or
/// `ducklake:postgres:` and the host, port and database of its connection, never its user nor
/// its password.
#[must_use]
pub fn manifest_location(catalog: &DuckLakeCatalog) -> String {
    match catalog.postgres() {
        Some(connection) => format!("ducklake:postgres:{}", without_credentials(connection)),
        None => format!("ducklake:{}", catalog.metadata),
    }
}

/// The code of a failure of the store that the person can put right, which the port gives: its
/// encryption, other writers, or a connection that does not verify its server. `None` for any
/// other failure.
#[must_use]
pub fn store_code(error: &AdapterError) -> Option<&'static str> {
    match error.cause::<PortError>()? {
        port @ (PortError::OtherEncryption { .. }
        | PortError::Contended { .. }
        | PortError::UnverifiedTls { .. }) => port.code(),
        _ => None,
    }
}
