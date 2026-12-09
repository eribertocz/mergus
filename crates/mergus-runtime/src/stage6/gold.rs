//! The DuckLake catalog of a `local` or `shared` gold, attached as `gold`.

use std::path::Path;

use mergus_adapter_ducklake::DuckLakeSession;
use mergus_ports::DuckLakeCatalog;

use super::{PublishTarget, RunPublication, resolve};
use crate::raw_open::{Encrypted, is_unencrypted};
use crate::{Catalog, PublicationStep, PublishError, RawError, Zone, ZoneStorage};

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
    /// The gold location, which a failure of its storage names (MG-REQ-0905.1).
    pub(super) location: String,
    /// The catalog.
    pub(super) catalog: DuckLakeCatalog,
    /// The one connection where it is attached.
    pub(super) session: DuckLakeSession,
}

/// Creates the data directory of `catalog`, then attaches it, once for the whole
/// publication: the adapter and every check borrow the connection of this session, which the
/// run's cancel token interrupts (MG-REQ-0905.4). It is attached encrypted when `target` is
/// (MG-REQ-1053.1).
///
/// # Errors
///
/// Fails with [`PublishError::Storage`] when the directory cannot be created, with
/// [`PublishError::Unencrypted`] when `target` is encrypted and the catalog exists
/// unencrypted, and with [`PublishError::Gold`] when the catalog cannot be attached
/// otherwise; all but the second name `location`.
pub(super) fn open(
    ports: &RunPublication<'_>,
    location: &str,
    catalog: DuckLakeCatalog,
    target: &PublishTarget,
) -> Result<GoldLake, PublishError> {
    let step = PublicationStep::Commit;
    let data = &catalog.data_path;
    ports
        .files
        .create_dir_all(Path::new(data))
        .map_err(PublishError::storage(
            location,
            step,
            &["create `", data, "`"].concat(),
        ))?;
    let session = if target.encrypted {
        DuckLakeSession::open(&Encrypted(ports.database), &catalog)
    } else {
        DuckLakeSession::open(ports.database, &catalog)
    };
    let session = session.map_err(|error| {
        if target.encrypted && is_unencrypted(&error) {
            PublishError::Unencrypted(Box::new(RawError::UnencryptedCatalog {
                zone: Zone::Gold,
                catalog: target.gold.catalog.name().to_owned(),
            }))
        } else {
            PublishError::gold(location, step, "be attached")(error)
        }
    })?;
    session.connection().interrupt_on(ports.cancel);
    Ok(GoldLake {
        location: location.to_owned(),
        catalog,
        session,
    })
}
