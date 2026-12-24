//! Where the gold of `prod` is, whatever environment is selected (MG-REQ-1206.2).

use std::path::Path;

use mergus_adapter_ducklake::{Zone, ZoneStorage, resolve_location, zone_storage};
use mergus_catalog::CatalogStore;
use mergus_ports::FileSystem;
use mergus_project::{Configuration, PROD};

/// The code of a `prod` gold location that cannot be read (MG-REQ-1203.3).
pub const PROD_UNREADABLE: &str = "MG-1203";

/// The `prod` gold location, its pointer, its manifest or a pinned table cannot be read
/// (MG-REQ-1203.3): the code [`PROD_UNREADABLE`].
#[derive(Debug, thiserror::Error)]
#[error("the `prod` gold location `{location}` cannot be read: {reason}")]
pub struct ProdUnreadable {
    /// The `prod` gold location.
    pub location: String,
    /// Why.
    pub reason: String,
}

/// The gold of `prod` of `configuration`: `[environments.prod].gold`, else `[gold]`
/// (MG-REQ-1206.2); `None` when it has none.
#[must_use]
pub fn prod_gold(configuration: &Configuration) -> Option<ZoneStorage> {
    let configuration = configuration.for_environment(PROD).ok()?;
    zone_storage(&configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
}

/// The catalog of the `prod` gold of the project at `root` with `configuration`, whatever
/// environment is selected; `None` when `prod` has no gold.
pub(crate) fn prod_catalog<'f>(
    files: &'f dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Option<CatalogStore<'f>> {
    let gold = prod_gold(configuration)?;
    Some(CatalogStore::local(
        files,
        &resolve_location(root, &gold.location),
    ))
}
