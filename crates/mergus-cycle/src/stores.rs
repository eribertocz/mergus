//! The store of a run is where the project gives it (MG-REQ-0530): one whose folder was moved has
//! all its data there, and one that cannot move is where its catalog remembers it.

use std::path::Path;

use mergus_adapter_ducklake::manifest_location;
use mergus_catalog::ManifestId;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind};
use mergus_contracts::{Diagnostic, Text, Told as _, text};
use mergus_load::{SqlCatalog, store_of, written};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, FileSystem, PortError, check_place,
};
use mergus_project::{Configuration, PROD, Warehouse};
use mergus_publish::{Stores, prod_warehouse, published_in};

use crate::names::taken;
use crate::places::{check_places, claim_places, claim_store};
use crate::{CycleError, CyclePorts, ProjectView, Stop};

/// The code of a store that is not where its catalog remembers it.
const REFUSED: &str = "MG-0506";

/// Checks, before a run writes anything, the store of the environment of `view` and that of
/// `prod`, which it can read, when they exist. One that moved without a data file its current
/// version needs is refused (MG-REQ-0530.3), and so is one that cannot move and whose catalog
/// remembers another place (MG-REQ-0530.6). A place that cannot be used, or that another project
/// uses, is refused too (MG-REQ-0538.4); one outside the folder of the project then says whose it
/// is. So is a name of the project that a table of a person has in the store (MG-REQ-0532.5).
///
/// A store that cannot be read is left to the step that opens it, which says why.
#[must_use]
pub fn check_stores(
    ports: &CyclePorts<'_>,
    database: &dyn Database,
    view: &ProjectView,
) -> Vec<Diagnostic> {
    let root = &view.read.root;
    let mut refused = check_places(ports.files, root, &view.read.configuration);
    refused.retain(|problem| !problem.warning);
    if refused.is_empty() {
        refused = claim_places(ports.files, root, &view.read.configuration);
    }
    if !refused.is_empty() {
        return refused;
    }
    let own = view.read.configuration.warehouse(root);
    let prod = Some(prod_warehouse(&view.every, root)).filter(|prod| *prod != own);
    let mut stores = vec![(own, view.read.configuration.clone())];
    let of_prod = view.every.for_environment(PROD).ok();
    stores.extend(prod.zip(of_prod));
    let mut refused = Vec::new();
    for (at, (warehouse, configuration)) in stores.iter().enumerate() {
        if !written(ports.files, &warehouse.catalog) {
            continue;
        }
        let store = store_of(configuration, root, &ports.catalog_secrets(), ports.files);
        let Ok(store) = store else { continue };
        if store.catalog.postgres().is_some()
            && let Ok(Some(other)) = claim_store(database, &store.catalog, configuration)
        {
            refused.push(other);
            continue;
        }
        let checked = database
            .connect(&DatabaseLocation::InMemory)
            .and_then(|mut connection| {
                check_place(connection.as_mut(), ports.files, &store.catalog)
            });
        match checked {
            // The run writes in its own store alone, and changes no table of a person there.
            Ok(()) if at == 0 => {
                refused.extend(taken(database, &store.catalog, view).unwrap_or_default());
            }
            Ok(()) => {}
            Err(error) => refused.extend(refusal(warehouse, &error)),
        }
    }
    refused
}

/// The refusal of the store `warehouse` for `error`; `None` when its place is not at fault.
fn refusal(warehouse: &Warehouse, error: &PortError) -> Option<Diagnostic> {
    let (code, hint) = match error {
        PortError::MovedWithoutData { folder, .. } => {
            (error.code()?, text!("cycle-bring-back", folder))
        }
        PortError::OtherEncryption { encrypted, .. } => (
            error.code()?,
            text!(
                "cycle-say-the-same-encryption",
                encrypted = encrypted.to_string()
            ),
        ),
        PortError::OtherDataPath { remembered, .. } => {
            (REFUSED, text!("cycle-put-back", remembered))
        }
        _ => return None,
    };
    let message = text!(
        "cycle-store-refused",
        location = warehouse.location.display(),
        error = error.text::<Text, _>()
    );
    Some(Diagnostic {
        hint: Some(hint),
        ..Diagnostic::of_code(code, message)
    })
}

/// The refusal of a rollback of the project at `root` to a manifest that names a store in another
/// place than the one it has today (MG-REQ-0530.5).
pub const MANIFEST_ELSEWHERE: &str = "MG-1214";

/// The place, other than those of the stores `here` of today, that the manifest `id` of the
/// project at `root` with `configuration` names for a table (MG-REQ-0530.5): the store was moved
/// after it was published. `None` when every table is where it says, or the manifest cannot be
/// read here.
#[must_use]
pub fn named_elsewhere(
    files: &dyn FileSystem,
    (root, configuration): (&Path, &Configuration),
    here: &[DuckLakeCatalog],
    id: &str,
) -> Option<String> {
    let here: Vec<String> = here.iter().map(manifest_location).collect();
    let published = published_in(files, &configuration.warehouse(root));
    let bytes = published.read_manifest(&ManifestId::parse(id)?).ok()?;
    let manifest: MergusManifest = serde_json::from_slice(&bytes).ok()?;
    let mut tables = manifest.tables.into_iter();
    tables
        .find(|table| {
            table.pin.kind == PinKind::DucklakeSnapshot && !here.contains(&table.location)
        })
        .map(|table| table.location)
}

/// The stores a run of the environment of `ports` in `view` uses, with their secrets resolved;
/// nothing is attached.
///
/// # Errors
///
/// Fails when the secret of a catalog in PostgreSQL does not resolve.
pub fn stores(ports: &CyclePorts<'_>, view: &ProjectView) -> Result<Stores, Stop> {
    let root = &view.read.root;
    let secrets = ports.catalog_secrets();
    let own = store_of(&view.read.configuration, root, &secrets, ports.files)?;
    let prod_warehouse = prod_warehouse(&view.every, root);
    let prod = if view.read.configuration.warehouse(root) == prod_warehouse {
        None
    } else {
        Some(prod_store(ports, root, &view.every)?)
    };
    Ok(Stores {
        own,
        prod,
        prod_warehouse,
    })
}

/// The store of `prod` of the project at `root` whose configuration of every environment is
/// `every`.
///
/// # Errors
///
/// Fails as [`stores`] fails.
pub(crate) fn prod_store(
    ports: &CyclePorts<'_>,
    root: &Path,
    every: &Configuration,
) -> Result<SqlCatalog, Stop> {
    let prod = every.for_environment(PROD).map_err(CycleError::from)?;
    Ok(store_of(
        &prod,
        root,
        &ports.catalog_secrets(),
        ports.files,
    )?)
}

/// Gives the tables of `manifest`, which the pointer of an environment moves to, their names in the
/// store of the project at `root` read as `configuration`, for the readers that use no manifest
/// (MG-REQ-0544.1).
///
/// # Errors
///
/// Fails with [`CycleError::Unreadable`] when the store cannot be opened or written, and with
/// [`CycleError::NoDatabase`] without a `database`; then no name moved.
pub fn move_names(
    ports: &CyclePorts<'_>,
    database: Option<&dyn Database>,
    (root, configuration): (&Path, &Configuration),
    manifest: &MergusManifest,
) -> Result<(), CycleError> {
    if !written(ports.files, &configuration.warehouse(root).catalog) {
        return Ok(());
    }
    let store = store_of(configuration, root, &ports.catalog_secrets(), ports.files)
        .map_err(|error| CycleError::Unreadable(error.text()))?;
    let database = database.ok_or(CycleError::NoDatabase)?;
    mergus_publish::move_names(database, &store.catalog, manifest)
        .map_err(|error| CycleError::Unreadable(error.text()))
}
