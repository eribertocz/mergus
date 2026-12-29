//! The names of the gold tables for the readers that use no manifest (MG-REQ-0544.1), when a
//! pointer moves and nothing is written: a promotion and a rollback.

use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::{DuckLakeSession, manifest_location};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::{Database, DuckLakeAccess, DuckLakeCatalog};

/// Gives each table of `manifest` that is in `store` its name, at the version it pins.
///
/// # Errors
///
/// Fails when the store cannot be opened or written.
pub fn move_names(
    database: &dyn Database,
    store: &DuckLakeCatalog,
    manifest: &MergusManifest,
) -> Result<(), AdapterError> {
    let location = manifest_location(store);
    let gold = DuckLakeSession::open(database, store, &DuckLakeAccess::default())?;
    let here = manifest
        .tables
        .iter()
        .filter(|table| table.location == location);
    gold.name_tables(here.filter_map(|table| {
        let version = table.data_version.as_deref()?;
        Some((table.name.as_str(), table.physical.as_str(), version))
    }))
}
