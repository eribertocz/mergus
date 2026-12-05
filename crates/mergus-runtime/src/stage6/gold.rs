//! The DuckLake catalog of a `local` or `shared` gold, attached as `gold`.

use std::path::Path;

use mergus_adapter_ducklake::DuckLakeSession;
use mergus_ports::DuckLakeCatalog;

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

/// The gold of one publication: its DuckLake catalog, attached once on `session`.
pub(super) struct GoldLake {
    /// The catalog.
    pub(super) catalog: DuckLakeCatalog,
    /// The one connection where it is attached.
    pub(super) session: DuckLakeSession,
}

/// Creates the data directory of `catalog`, then attaches it, once for the whole
/// publication: the adapter and every check borrow the connection of this session.
///
/// # Errors
///
/// Fails with [`PublishError::Gold`] when the directory cannot be created or the catalog
/// cannot be attached.
pub(super) fn open(
    ports: &RunPublication<'_>,
    catalog: DuckLakeCatalog,
) -> Result<GoldLake, PublishError> {
    ports
        .files
        .create_dir_all(Path::new(&catalog.data_path))
        .map_err(|error| PublishError::Gold {
            step: PublicationStep::Commit,
            message: error.to_string(),
        })?;
    let session = DuckLakeSession::open(ports.database, &catalog)
        .map_err(PublishError::gold(PublicationStep::Commit))?;
    Ok(GoldLake { catalog, session })
}
