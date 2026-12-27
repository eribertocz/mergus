//! The DuckLake catalog of a `local` or `shared` gold, attached as `gold`.

use mergus_contracts::{Text, text};
use std::collections::BTreeMap;
use std::path::Path;

use mergus_adapter_ducklake::{
    Catalog, DuckLakeSession, Encrypted, ZoneStorage, is_unencrypted, resolve_location,
};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind};
use mergus_ports::DuckLakeCatalog;

use super::place::ProdGold;
use super::tables::{PlanTable, Tables};
use super::{PublishTarget, RunPublication};
use crate::{PublicationStep, PublishError};

/// The name the gold catalog is attached as: never `gold`, the first part of the name of each
/// gold table, which the integrity checks read (MG-REQ-0234.3).
pub(super) const GOLD_ALIAS: &str = "mergus_gold";

/// The DuckLake catalog of the gold `storage` of the project at `root`: a relative catalog
/// file or data path is under `root`.
///
/// # Errors
///
/// Fails, with a message, for a `cloud` catalog, which a publishing run refuses before
/// executing (MG-REQ-0719.6).
pub fn catalog(root: &Path, storage: &ZoneStorage) -> Result<DuckLakeCatalog, Text> {
    let resolved = |file: &str| resolve_location(root, file).display().to_string();
    let catalog = match &storage.catalog {
        Catalog::DuckDb { file } => Catalog::DuckDb {
            file: resolved(file),
        },
        Catalog::Sqlite { file } => Catalog::Sqlite {
            file: resolved(file),
        },
        Catalog::Postgres { .. } => {
            return Err(text!("publish-no-cloud-gold"));
        }
    };
    let metadata = catalog
        .attach(None)
        .and_then(|attach| attach.strip_prefix("ducklake:").map(str::to_owned))
        .ok_or_else(|| text!("publish-no-attach"))?;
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

/// The `location` of the DuckLake catalog `catalog` in a manifest: its metadata catalog
/// attach string, `ducklake:<file>` or `ducklake:sqlite:<file>` (MG-REQ-0254.8).
#[must_use]
pub fn manifest_location(catalog: &DuckLakeCatalog) -> String {
    ["ducklake:", catalog.metadata.as_str()].concat()
}

/// `manifest`, whose DuckLake tables are all in the gold `catalog`, with the place that gold has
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

/// The gold of one publication: its DuckLake catalog, attached once on `session`.
pub(super) struct GoldLake {
    /// The gold location, which a failure of its storage names (MG-REQ-0905.1).
    pub(super) location: String,
    /// The catalog.
    pub(super) catalog: DuckLakeCatalog,
    /// The data path of it and of the gold of `prod` it copies entries from, by manifest
    /// location (MG-REQ-0254.8).
    pub(super) data_paths: BTreeMap<String, String>,
    /// The one connection where it is attached.
    pub(super) session: DuckLakeSession,
}

/// Creates the data directory of `catalog`, then attaches it, once for the whole
/// publication: the adapter and every check borrow the connection of this session, which the
/// run's cancel token interrupts (MG-REQ-0905.4). It is attached encrypted when `target` is
/// (MG-REQ-1053.1). The gold of `prod` is attached beside it when `tables` copies entries from
/// there.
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
    (target, tables, prod): (&PublishTarget, &Tables, Option<&ProdGold>),
) -> Result<GoldLake, PublishError> {
    let step = PublicationStep::Commit;
    let data = &catalog.data_path;
    ports
        .files
        .create_dir_all(Path::new(data))
        .map_err(PublishError::storage(
            location,
            step,
            text!("publish-to-create", path = data),
        ))?;
    let session = if target.encrypted {
        DuckLakeSession::open(&Encrypted(ports.database), &catalog)
    } else {
        DuckLakeSession::open(ports.database, &catalog)
    };
    let session = session.map_err(|error| {
        if target.encrypted && is_unencrypted(&error) {
            PublishError::Unencrypted {
                catalog: target.gold.catalog.name().to_owned(),
            }
        } else {
            PublishError::gold(location, step, text!("publish-to-be-attached"))(error)
        }
    })?;
    session.connection().interrupt_on(ports.cancel);
    let mut stored = vec![&catalog];
    if let Some(prod) = prod.filter(|_| tables.planned.iter().any(|table| table.elsewhere)) {
        prod.attach(&session, tables.planned.iter().map(PlanTable::place))?;
        stored.push(&prod.catalog);
    }
    Ok(GoldLake {
        location: location.to_owned(),
        data_paths: data_paths(stored),
        catalog,
        session,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use arrow::array::AsArray;
    use arrow::datatypes::Int64Type;
    use mergus_adapter_ducklake::{Catalog, Clients, Profile, Zone, ZoneStorage};
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
    use mergus_ports::{
        Database, DatabaseConnection, DatabaseLocation, Environment, Extension, FileSystem,
        PortError, SqlValue, sql,
    };

    use super::{catalog, manifest_location};

    /// A connection to an in-memory database, or `None` outside CI when `extension` cannot
    /// be downloaded.
    fn connection(extension: Extension) -> Option<Box<dyn DatabaseConnection>> {
        let in_ci = RealEnvironment.var("CI").is_some();
        let cache = RealEnvironment.cache_dir()?;
        let mut connection = RealDatabase::new(&cache)
            .connect(&DatabaseLocation::InMemory)
            .unwrap();
        match connection.load_extension(extension) {
            Ok(()) => Some(connection),
            Err(error @ PortError::ExtensionUnavailable { .. }) => {
                assert!(!in_ci, "{error}");
                None
            }
            Err(error) => panic!("{error}"),
        }
    }

    /// MG-REQ-0254.8: the manifest location of a DuckLake gold is the attach string of its
    /// metadata catalog, and with `data_path` a consumer attaches it and reads its tables.
    #[test]
    fn mg_req_0254_ducklake_location_is_attachable() {
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/ducklake-location");
        let _ = RealFileSystem.remove_dir_all(&root);
        let storage = ZoneStorage {
            zone: Zone::Gold,
            profile: Profile::Local,
            location: "gold".to_owned(),
            catalog: Catalog::DuckDb {
                file: "gold/catalog.ducklake".to_owned(),
            },
            data_path: "gold/data".to_owned(),
            clients: Clients::OneProcess,
        };
        let lake = catalog(&root, &storage).unwrap();
        let location = manifest_location(&lake);
        let file = root.join("gold/catalog.ducklake").display().to_string();
        assert_eq!(location, format!("ducklake:{file}"));
        assert_eq!(
            lake.data_path,
            format!("{}/", root.join("gold/data").display())
        );

        let Some(mut writer) = connection(Extension::DuckLake) else {
            return;
        };
        RealFileSystem
            .create_dir_all(&PathBuf::from(&lake.data_path))
            .unwrap();
        writer.attach_ducklake(&lake).unwrap();
        writer
            .execute(
                &sql!("CREATE TABLE mergus_gold.t AS SELECT * FROM range(3) AS r(n)"),
                &[],
            )
            .unwrap();
        drop(writer);

        let mut consumer = connection(Extension::DuckLake).unwrap();
        let attach = [SqlValue::Text(location), SqlValue::Text(lake.data_path)];
        consumer
            .execute(&sql!("ATTACH ? AS consumer (DATA_PATH ?)"), &attach)
            .unwrap();
        let batches = consumer
            .query_arrow(&sql!("SELECT count(*) FROM consumer.t"), &[])
            .unwrap();
        let count = batches[0].column(0).as_primitive::<Int64Type>().value(0);
        assert_eq!(count, 3);
    }
}
