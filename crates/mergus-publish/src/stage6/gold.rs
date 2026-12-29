//! The store a run publishes gold in.

use mergus_contracts::text;
use std::collections::BTreeMap;
use std::path::Path;

use mergus_adapter_ducklake::{DuckLakeSession, manifest_location};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind};
use mergus_ports::{DuckLakeAccess, DuckLakeCatalog};

use super::RunPublication;
use super::place::ProdGold;
use super::tables::{PlanTable, Tables};
use crate::{PublicationStep, PublishError};

/// `manifest`, whose DuckLake tables are all in the store `catalog`, with the place it has
/// today: its folder may have been moved since the manifest was published (MG-REQ-0530.2).
#[must_use]
pub fn placed_today(mut manifest: MergusManifest, catalog: &DuckLakeCatalog) -> MergusManifest {
    let location = manifest_location(catalog);
    let tables = manifest.tables.iter_mut();
    for table in tables.filter(|table| table.pin.kind == PinKind::DucklakeSnapshot) {
        table.location.clone_from(&location);
    }
    for stored in &mut manifest.catalogs {
        // A manifest of an old release names no `data_path`, and needs none in its own place.
        if stored.location != location || stored.data_path.is_some() {
            stored.location.clone_from(&location);
            stored.data_path = Some(catalog.data_path.clone());
        }
    }
    manifest
}

/// The data path of each of `catalogs`, by its manifest `location`: the `data_path` of its
/// `catalogs[]` entry (MG-REQ-0254.8).
fn data_paths(catalogs: Vec<&DuckLakeCatalog>) -> BTreeMap<String, String> {
    catalogs
        .into_iter()
        .map(|catalog| (manifest_location(catalog), catalog.data_path.clone()))
        .collect()
}

/// The store of one publication, attached once on `session`.
pub(super) struct GoldLake {
    /// The folder of the store, which a failure of its storage names (MG-REQ-0905.1).
    pub(super) location: String,
    /// The catalog.
    pub(super) catalog: DuckLakeCatalog,
    /// The data path of it and of the store of `prod` it copies entries from, by manifest
    /// location (MG-REQ-0254.8).
    pub(super) data_paths: BTreeMap<String, String>,
    /// The one connection where it is attached.
    pub(super) session: DuckLakeSession,
}

/// Makes the folder of the data of `own`, then attaches the store, once for the whole
/// publication: the adapter and every check borrow the connection of this session, which the
/// run's cancel token interrupts (MG-REQ-0905.4). The store of `prod` is attached beside it when
/// `tables` copies entries from there.
///
/// # Errors
///
/// Fails with [`PublishError::Storage`] when the folder cannot be made, and with
/// [`PublishError::Gold`] when the store cannot be attached; both name `location`.
pub(super) fn open(
    ports: &RunPublication<'_>,
    (location, own): (&str, &DuckLakeCatalog),
    (tables, prod): (&Tables, Option<&ProdGold>),
) -> Result<GoldLake, PublishError> {
    let step = PublicationStep::Commit;
    let catalog = own.clone();
    let mut folders = vec![catalog.data_path.as_str()];
    let file = catalog
        .sqlite()
        .and_then(|file| Path::new(file).parent()?.to_str());
    folders.extend(file);
    for folder in folders {
        let made = ports.files.create_dir_all(Path::new(folder));
        made.map_err(PublishError::storage(
            location,
            step,
            text!("publish-to-create", path = folder),
        ))?;
    }
    let access = DuckLakeAccess::default();
    let session = DuckLakeSession::open(ports.database, &catalog, &access).map_err(
        PublishError::gold(location, step, text!("publish-to-be-attached")),
    )?;
    session.connection().interrupt_on(ports.cancel);
    let mut stored = vec![&catalog];
    if let Some(prod) = prod.filter(|_| tables.planned.iter().any(|table| table.elsewhere)) {
        prod.attach(&session, tables.planned.iter().map(PlanTable::place))?;
        stored.push(prod.catalog());
    }
    Ok(GoldLake {
        location: location.to_owned(),
        data_paths: data_paths(stored),
        catalog,
        session,
    })
}
