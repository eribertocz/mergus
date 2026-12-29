//! Where the store of `prod` is, whatever environment is selected (MG-REQ-1206.2).

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_ports::FileSystem;
use mergus_project::{Configuration, PROD, Warehouse};

/// The code of a `prod` store that cannot be read (MG-REQ-1203.3).
pub const PROD_UNREADABLE: &str = "MG-1203";

/// The store of `prod`, its pointer, its manifest or a pinned table cannot be read
/// (MG-REQ-1203.3): the code [`PROD_UNREADABLE`].
#[derive(Debug, thiserror::Error)]
pub struct ProdUnreadable {
    /// The folder of the store of `prod`.
    pub location: String,
    /// Why.
    pub reason: Text,
}

impl Told for ProdUnreadable {
    fn text(&self) -> Text {
        text!(
            "publish-prod-unreadable",
            location = &self.location,
            reason = &self.reason
        )
    }
}

displayed!(ProdUnreadable);

/// The store of `prod` of the project at `root` with `configuration`, whatever environment is
/// selected (MG-REQ-1206.2).
#[must_use]
pub fn prod_warehouse(configuration: &Configuration, root: &Path) -> Warehouse {
    // Every project declares `prod`; its configuration is the project's own otherwise.
    configuration.for_environment(PROD).map_or_else(
        |_| configuration.warehouse(root),
        |prod| prod.warehouse(root),
    )
}

/// The published documents of `warehouse`, where the pointer and the lease of each environment
/// lie (MG-REQ-0538.4).
#[must_use]
pub fn published_in<'f>(files: &'f dyn FileSystem, warehouse: &Warehouse) -> CatalogStore<'f> {
    CatalogStore::local(files, &warehouse.published)
}
