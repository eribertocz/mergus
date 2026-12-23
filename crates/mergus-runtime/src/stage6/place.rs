//! Where stage 6 reads each gold table: in the gold it publishes to, at the version it
//! publishes, or, for an entry copied from the `prod` manifest of another gold, in the gold of
//! `prod` at the pin of the entry (MG-REQ-1202.1, MG-REQ-0234.3).

use std::path::Path;

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::DuckLakeSession;
use mergus_catalog::PinnedTable;
use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_ports::{DuckLakeCatalog, SqlValue, quote_identifier};

use super::documents::gold_columns;
use super::gold::{self, GOLD_ALIAS, manifest_location};
use super::tables::{PlanTable, Start, published_names};
use super::{RunPublication, failed};
use crate::reuse::prod_gold;
use crate::{PublicationStep, PublishError, ReadProject, ReuseError};

/// The name the gold of `prod` is attached as, when it is not the one published to.
pub(super) const PROD_ALIAS: &str = "prod_gold";

/// Where one gold table is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place<'t> {
    /// The catalog its table is in.
    pub(super) alias: &'static str,
    /// Its table there.
    pub(super) physical: &'t str,
    /// The snapshot of the gold of `prod` it is read at; `None` in the gold published to.
    pin: Option<&'t str>,
}

impl<'t> Place<'t> {
    /// The table `physical` of the gold published to.
    pub(super) fn own(physical: &'t str) -> Self {
        Self {
            alias: GOLD_ALIAS,
            physical,
            pin: None,
        }
    }

    /// The table of `entry` in the gold of `prod`.
    pub(super) fn of_prod(entry: &'t Table) -> Self {
        Self {
            alias: PROD_ALIAS,
            physical: &entry.physical,
            pin: entry.pin.snapshot_id.as_deref(),
        }
    }

    /// The version it is read at by a publication of `version`.
    pub(super) fn at(&self, version: &VersionRef) -> VersionRef {
        self.pinned().unwrap_or_else(|| version.clone())
    }

    /// The version its entry pins; `None` in the gold published to.
    pub(super) fn pinned(&self) -> Option<VersionRef> {
        self.pin.map(VersionRef::new)
    }

    /// Its table, quoted, as a query names it.
    pub(super) fn relation(&self) -> String {
        let (alias, physical) = (
            quote_identifier(self.alias),
            quote_identifier(self.physical),
        );
        [alias, physical].join(".")
    }

    /// How a session reads it by the logical `name`, in a publication of `version`.
    pub(super) fn table(&self, name: &str, version: &VersionRef) -> PinnedTable {
        PinnedTable {
            name: name.to_owned(),
            location: self.alias.to_owned(),
            table: self.physical.to_owned(),
            version: self.at(version),
        }
    }
}

/// The gold of `prod`, when the run publishes to another one.
pub(super) struct ProdGold {
    /// Its location, which a failure to read it names.
    location: String,
    /// Its catalog, attached as [`PROD_ALIAS`].
    pub(super) catalog: DuckLakeCatalog,
}

impl ProdGold {
    /// The gold of `prod` that the run of the project at `root`, which publishes to `own`,
    /// copies entries from; `None` when it copies none, or `own` is that gold.
    pub(super) fn of(
        ports: &RunPublication<'_>,
        root: &Path,
        own: &DuckLakeCatalog,
    ) -> Option<Self> {
        let every = ports.every.filter(|_| ports.prod.is_some())?;
        let storage = prod_gold(every)?;
        let catalog = gold::catalog(root, &storage).ok()?;
        (Path::new(&catalog.metadata) != Path::new(&own.metadata)).then(|| Self {
            location: storage.location.clone(),
            catalog: DuckLakeCatalog {
                alias: PROD_ALIAS.to_owned(),
                ..catalog
            },
        })
    }

    /// Its location in a manifest (MG-REQ-0254.8).
    pub(super) fn at(&self) -> String {
        manifest_location(&self.catalog)
    }

    /// Whether the table of `entry` is in this gold.
    pub(super) fn holds(&self, entry: &Table) -> bool {
        entry.location == self.at()
    }

    /// Attaches it on `session`, read-only: only `prod` writes to it. An encrypted one is read
    /// as any other. Then finds each table of `places` that is in it at its pin.
    ///
    /// # Errors
    ///
    /// Fails with `MG-1203` when it, or one of the tables, cannot be read (MG-REQ-1203.3).
    pub(super) fn attach<'t>(
        &self,
        session: &DuckLakeSession,
        places: impl Iterator<Item = Place<'t>>,
    ) -> Result<(), PublishError> {
        let sql = format!(
            // sql: identifiers quoted by quote_identifier
            "ATTACH ? AS {} (DATA_PATH ?, READ_ONLY)",
            quote_identifier(PROD_ALIAS)
        );
        let params = [
            SqlValue::Text(self.at()),
            SqlValue::Text(self.catalog.data_path.clone()),
        ];
        let unreadable = |reason: String| {
            let location = self.location.clone();
            let error = ReuseError::ProdUnreadable { location, reason };
            let (code, message) = (error.code(), error.to_string());
            failed(PublicationStep::Tests, "gold", code, message)
        };
        let mut connection = session.connection();
        connection
            .execute(&sql, &params)
            .map_err(|error| unreadable(error.to_string()))?;
        for place in places.filter(|place| place.alias == PROD_ALIAS) {
            gold_columns(connection.as_mut(), place, None).map_err(unreadable)?;
        }
        Ok(())
    }
}

/// The tables of the current manifest that `planned`, the models of the plan, leaves out and
/// that were copied from the `prod` manifest of another gold: each is the `prod` entry of now,
/// as the manifest pins that gold at one snapshot (MG-REQ-0258.4), and one `prod` no longer has
/// leaves the publication.
pub(super) fn left_out(
    read: &ReadProject,
    planned: &[PlanTable],
    ((previous, prod), _, gold): Start<'_>,
) -> Vec<PlanTable> {
    let (Some(previous), Some(prod), Some(gold)) = (previous, prod, gold) else {
        return Vec::new();
    };
    let held = |name: &str| {
        let mut tables = previous.tables.iter();
        tables.any(|table| table.name == name && gold.holds(table))
    };
    published_names(read)
        .into_iter()
        .filter(|(_, name)| held(name) && !planned.iter().any(|table| &table.name == name))
        .filter_map(|(model, name)| {
            let entry = prod.tables.iter().find(|table| table.name == name)?;
            Some(PlanTable {
                model: model.to_owned(),
                name,
                physical: entry.physical.clone(),
                definition: entry.definition.clone().unwrap_or_default(),
                fingerprint: entry.fingerprint.clone().unwrap_or_default(),
                rows: None,
                previous: Some(entry.clone()),
                copied: true,
                reused: false,
                elsewhere: true,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use mergus_adapter::VersionRef;
    use mergus_adapter_ducklake::DuckLakeSession;
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
    use mergus_ports::{
        Database, DatabaseLocation, DuckLakeCatalog, Environment, Extension, FileSystem, PortError,
    };

    use super::{PROD_ALIAS, Place, ProdGold};

    /// The database of the tests, and a gold of `prod` in `root` that holds the table `t` at its
    /// snapshot 1; `None` outside CI when the DuckLake extension cannot be downloaded.
    fn gold_of_prod(root: &Path) -> Option<(RealDatabase, ProdGold)> {
        let _ = RealFileSystem.remove_dir_all(root);
        RealFileSystem.create_dir_all(&root.join("data")).unwrap();
        let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
        let mut writer = database.connect(&DatabaseLocation::InMemory).unwrap();
        if let Err(error) = writer.load_extension(Extension::DuckLake) {
            let offline = matches!(error, PortError::ExtensionUnavailable { .. });
            assert!(offline && RealEnvironment.var("CI").is_none(), "{error}");
            return None;
        }
        let catalog = DuckLakeCatalog {
            alias: PROD_ALIAS.to_owned(),
            metadata: root.join("catalog.ducklake").display().to_string(),
            data_path: [root.join("data").to_str().unwrap(), "/"].concat(),
        };
        writer.attach_ducklake(&catalog).unwrap();
        let create = "CREATE TABLE prod_gold.t AS SELECT 1 AS n";
        writer.execute(create, &[]).unwrap();
        let location = "gold".to_owned();
        Some((database, ProdGold { location, catalog }))
    }

    /// MG-REQ-1202.1: nothing of a run of another environment writes to the gold of `prod`.
    #[test]
    fn mg_req_1202_1_the_gold_of_prod_is_attached_read_only() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/prod-gold");
        let Some((database, prod)) = gold_of_prod(&root) else {
            return;
        };
        let connection = database.connect(&DatabaseLocation::InMemory).unwrap();
        let session = DuckLakeSession::on(connection, "gold");
        session
            .connection()
            .load_extension(Extension::DuckLake)
            .unwrap();
        let place = |pin| Place {
            alias: PROD_ALIAS,
            physical: "t",
            pin,
        };
        prod.attach(&session, [place(Some("1"))].into_iter())
            .unwrap();
        for write in [
            "INSERT INTO prod_gold.t VALUES (2)",
            "DELETE FROM prod_gold.t",
            "DROP TABLE prod_gold.t",
            "CREATE TABLE prod_gold.u AS SELECT 1 AS n",
        ] {
            let error = session.connection().execute(write, &[]).unwrap_err();
            assert!(error.to_string().contains("read-only"), "{write}: {error}");
        }
        // One it pins at a snapshot that does not hold it.
        session
            .connection()
            .execute("DETACH prod_gold", &[])
            .unwrap();
        let missing = prod.attach(&session, [place(Some("0"))].into_iter());
        let error = missing.unwrap_err().to_string();
        assert!(error.contains("the `prod` gold location `gold`"), "{error}");
        assert_eq!(place(Some("0")).at(&VersionRef::new("5")).as_str(), "0");
        assert_eq!(Place::own("t").at(&VersionRef::new("5")).as_str(), "5");
    }
}
