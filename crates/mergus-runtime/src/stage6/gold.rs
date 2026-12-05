//! The DuckLake catalog of a `local` or `shared` gold, attached as `gold`.

use std::path::Path;
use std::sync::Arc;

use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::DuckLakeCatalog;

use super::lake::GoldLake;
use super::{RunPublication, resolve};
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

/// Creates the data directory of `catalog`, then opens its gold adapter. Steps 3 and 4
/// attach the catalog again, so the adapter closes it once step 2 commits.
///
/// # Errors
///
/// Fails with [`PublishError::Gold`] when the directory cannot be created or the catalog
/// cannot be attached.
pub(super) fn open<'a>(
    ports: &RunPublication<'a>,
    catalog: &DuckLakeCatalog,
) -> Result<GoldLake<'a>, PublishError> {
    let failed = |message: String| PublishError::Gold {
        step: PublicationStep::Commit,
        message,
    };
    ports
        .files
        .create_dir_all(Path::new(&catalog.data_path))
        .map_err(|error| failed(error.to_string()))?;
    let clock = Arc::clone(&ports.adapter_clock);
    let adapter = DuckLakeAdapter::open(ports.database, catalog, Arc::clone(&clock))
        .map_err(|error| failed(error.to_string()))?;
    Ok(GoldLake::new(ports.database, catalog, clock, adapter))
}
