//! The store a project publishes in, as a run finds it.

#![cfg(test)]

use mergus_adapter_ducklake::{SqlCatalog, store_catalog};
use mergus_project::ReadProject;
use mergus_publish::Stores;

/// The store of `read`, in SQLite, with the environment it has selected.
pub fn own_store(read: &ReadProject) -> Stores {
    let warehouse = read.configuration.warehouse(&read.root);
    let own = SqlCatalog {
        catalog: store_catalog(&warehouse, None).unwrap(),
        name: warehouse.catalog.name(),
        snapshot: None,
    };
    Stores {
        own,
        prod: None,
        prod_warehouse: warehouse,
    }
}
