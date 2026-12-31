//! The publication that a stopped command left between its commit and its pointer, ended by the next
//! command that writes the environment (MG-REQ-0906.4).

use std::sync::Arc;

use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeSession, SqlCatalog};
use mergus_catalog::ManifestId;
use mergus_contracts::text;
use mergus_ports::{Clock, Database, DuckLakeAccess, FileSystem};
use mergus_project::{Catalog, Warehouse};

use crate::{Ending, PointerLease, PublicationStep, PublishError, finish_left, published_in};

/// What [`finish_publication`] reads and writes through.
#[derive(Clone)]
pub struct LeftPorts<'a> {
    /// The files of the catalog of the environment.
    pub files: &'a dyn FileSystem,
    /// The DuckDB that attaches the store.
    pub database: &'a dyn Database,
    /// The clock of the pointer's `moved_at`.
    pub clock: &'a dyn Clock,
    /// The clock of the adapter of the store.
    pub adapter_clock: Arc<dyn Clock>,
}

/// Ends the last publication of `environment` in `store`, that of `warehouse`, when the command that
/// committed it stopped before its pointer moved, and returns its manifest; `None` when there is
/// none, or when the store was never written. A command that writes the environment calls it once it
/// holds its `lease`, before anything else.
///
/// # Errors
///
/// Fails as [`finish_left`] fails, and when the store cannot be attached.
pub fn finish_publication(
    ports: &LeftPorts<'_>,
    (store, warehouse): (&SqlCatalog, &Warehouse),
    environment: &str,
    lease: &dyn PointerLease,
) -> Result<Option<ManifestId>, PublishError> {
    if let Catalog::Sqlite { file } = &warehouse.catalog
        && !ports.files.exists(file).unwrap_or(true)
    {
        return Ok(None);
    }
    let location = warehouse.location.display().to_string();
    let attached =
        DuckLakeSession::open(ports.database, &store.catalog, &DuckLakeAccess::default());
    let session = attached.map_err(PublishError::gold(
        &location,
        PublicationStep::Commit,
        text!("publish-to-be-attached"),
    ))?;
    let mut gold = DuckLakeAdapter::on(session, Arc::clone(&ports.adapter_clock));
    let ending = Ending {
        catalog: &published_in(ports.files, warehouse),
        environment,
        location: &location,
        clock: ports.clock,
        lease: Some(lease),
    };
    finish_left(&ending, &mut gold)
}
