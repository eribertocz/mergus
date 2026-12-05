//! The DuckLake catalog of a `local` or `shared` gold, attached as `gold`.

use std::path::Path;
use std::sync::Arc;

use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::{Clock, Database, DuckLakeCatalog};

use super::resolve;
use crate::{Catalog, PublicationStep, PublishError, ZoneStorage};

/// The name the gold catalog is attached as.
pub(super) const GOLD_ALIAS: &str = "gold";

/// The DuckLake catalog of the gold `storage` of the project at `root`: a relative catalog
/// file or data path is under `root`.
///
/// # Errors
///
/// Fails, with a message, for a `cloud` catalog, which a publishing run refuses before
/// executing (MG-REQ-0719.6).
pub(super) fn catalog(root: &Path, storage: &ZoneStorage) -> Result<DuckLakeCatalog, String> {
    let resolved = |file: &str| resolve(root, file).display().to_string();
    let catalog = match &storage.catalog {
        Catalog::DuckDb { file } => Catalog::DuckDb {
            file: resolved(file),
        },
        Catalog::Sqlite { file } => Catalog::Sqlite {
            file: resolved(file),
        },
        Catalog::Postgres { .. } => {
            return Err("a `cloud` gold cannot be published in this phase".to_owned());
        }
    };
    let metadata = catalog
        .attach(None)
        .and_then(|attach| attach.strip_prefix("ducklake:").map(str::to_owned))
        .ok_or_else(|| "the gold catalog has no attach string".to_owned())?;
    let mut data_path = resolved(&storage.data_path);
    if !data_path.ends_with('/') {
        data_path.push('/');
    }
    Ok(DuckLakeCatalog {
        alias: GOLD_ALIAS.to_owned(),
        metadata,
        data_path,
    })
}

/// Opens the gold adapter of `catalog`.
///
/// # Errors
///
/// Fails with [`PublishError::Gold`] when the catalog cannot be attached.
pub(super) fn open(
    database: &dyn Database,
    catalog: &DuckLakeCatalog,
    clock: Arc<dyn Clock>,
) -> Result<DuckLakeAdapter, PublishError> {
    DuckLakeAdapter::open(database, catalog, clock).map_err(|error| PublishError::Gold {
        step: PublicationStep::Commit,
        message: error.to_string(),
    })
}
