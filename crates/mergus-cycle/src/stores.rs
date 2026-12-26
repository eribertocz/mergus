//! The stores of a run are where the project gives them (MG-REQ-0530): one whose folder was moved
//! has all its data there, and one that cannot move is where its catalog remembers it.

use std::path::Path;

use mergus_adapter_ducklake::{Catalog, Zone, ZoneStorage, resolve_location, zone_storage};
use mergus_catalog::{CatalogStore, ManifestId};
use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind};
use mergus_load::raw_catalog;
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, FileSystem, PortError, check_place,
};
use mergus_project::Configuration;
use mergus_publish::{gold_lake, manifest_location, prod_gold};

use crate::ProjectView;

/// The codes of a gold and of a raw or ops store that is not where its catalog remembers it.
const GOLD_REFUSED: &str = "MG-0902";
const RAW_REFUSED: &str = "MG-0506";

/// Checks, before a run writes anything, each store of `view` that exists: raw, gold and ops of
/// its environment, and the gold of `prod`, which it can read. One that moved without a data file
/// its current version needs is refused (MG-REQ-0530.3), and so is one that cannot move and whose
/// catalog remembers another place (MG-REQ-0530.6), each naming its zone. Nothing is changed.
///
/// A store that cannot be read is left to the step that opens it, which says why.
#[must_use]
pub fn check_stores(
    files: &dyn FileSystem,
    database: &dyn Database,
    view: &ProjectView,
) -> Vec<Diagnostic> {
    let root = &view.read.root;
    let mut stores = zone_storage(&view.read.configuration);
    let prod = prod_gold(&view.every).filter(|prod| !stores.contains(prod));
    stores.extend(prod);
    let refused = stores.iter().filter_map(|storage| {
        let lake = lake(files, root, storage)?;
        let mut connection = database.connect(&DatabaseLocation::InMemory).ok()?;
        let error = check_place(connection.as_mut(), files, &lake).err()?;
        refusal(storage, &error)
    });
    refused.collect()
}

/// The catalog of `storage` of the project at `root`, as the run attaches it; `None` for one that
/// no file holds yet, or that is not in a file.
fn lake(files: &dyn FileSystem, root: &Path, storage: &ZoneStorage) -> Option<DuckLakeCatalog> {
    let (Catalog::DuckDb { file } | Catalog::Sqlite { file }) = &storage.catalog else {
        return None;
    };
    if !files.exists(&resolve_location(root, file)).ok()? {
        return None;
    }
    match storage.zone {
        Zone::Gold => gold_lake(root, storage).ok(),
        Zone::Raw | Zone::Ops => raw_catalog(files, storage, root, None).ok(),
    }
}

/// The refusal of the store `storage` for `error`; `None` when its place is not at fault.
fn refusal(storage: &ZoneStorage, error: &PortError) -> Option<Diagnostic> {
    let zone = storage.zone.name();
    let (code, hint) = match error {
        PortError::MovedWithoutData { folder, .. } => (
            error.code()?,
            format!("Bring the whole folder of the {zone} store to `{folder}` again."),
        ),
        PortError::OtherDataPath { remembered, .. } => (
            if storage.zone == Zone::Gold {
                GOLD_REFUSED
            } else {
                RAW_REFUSED
            },
            format!("Put the data of the {zone} store back in `{remembered}`."),
        ),
        _ => return None,
    };
    let message = format!(
        "the {zone} store `{}` cannot be used: {error}",
        storage.location
    );
    Some(Diagnostic {
        hint: Some(hint),
        ..Diagnostic::of_code(code, message)
    })
}

/// The refusal of a rollback of the project at `root` to a manifest that names a gold in another
/// place than the one it has today (MG-REQ-0530.5).
pub const MANIFEST_ELSEWHERE: &str = "MG-1214";

/// The place, other than those the golds of `configurations` have today, that the manifest `id`
/// of the first of them names for a table (MG-REQ-0530.5): the store was moved after it was
/// published. `None` when every table is where it says, or the manifest cannot be read here.
#[must_use]
pub fn named_elsewhere(
    files: &dyn FileSystem,
    root: &Path,
    configurations: [&Configuration; 2],
    id: &str,
) -> Option<String> {
    let gold = |configuration| {
        let mut zones = zone_storage(configuration).into_iter();
        zones.find(|storage| storage.zone == Zone::Gold)
    };
    let own = gold(configurations[0])?;
    let golds = [Some(own.clone()), prod_gold(configurations[1])];
    let here = golds.iter().flatten();
    let here: Vec<String> = here
        .filter_map(|gold| Some(manifest_location(&gold_lake(root, gold).ok()?)))
        .collect();
    let store = CatalogStore::local(files, &resolve_location(root, &own.location));
    let bytes = store.read_manifest(&ManifestId::parse(id)?).ok()?;
    let manifest: MergusManifest = serde_json::from_slice(&bytes).ok()?;
    let mut tables = manifest.tables.into_iter();
    tables
        .find(|table| {
            table.pin.kind == PinKind::DucklakeSnapshot && !here.contains(&table.location)
        })
        .map(|table| table.location)
}
