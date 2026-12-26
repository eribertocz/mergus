//! Where stage 6 reads each gold table: in the gold it publishes to, at the version it
//! publishes, or, for an entry copied from the `prod` manifest of another gold, in the gold of
//! `prod` at the pin of the entry (MG-REQ-1202.1, MG-REQ-0234.3).

use std::collections::BTreeSet;
use std::path::Path;

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::DuckLakeSession;
use mergus_catalog::PinnedTable;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_ports::{
    DuckLakeCatalog, SqlText, SqlValue, placed_elsewhere, quote_identifier, quote_qualified, sql,
};
use mergus_project::{Configuration, ReadProject};

use super::documents::gold_columns;
use super::failed;
use super::gold::{self, GOLD_ALIAS, manifest_location, placed_today};
use super::tables::{PlanTable, Start, published_names};
use crate::{PROD_UNREADABLE, ProdUnreadable, PublicationStep, PublishError, prod_gold};

/// The name the gold of `prod` is attached as, when it is not the one published to.
pub(super) const PROD_ALIAS: &str = "mergus_prod_gold";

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
    pub(super) fn relation(&self) -> SqlText {
        quote_qualified(&[self.alias, self.physical])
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
    /// Its catalog, which [`Self::attach`] attaches as [`PROD_ALIAS`].
    pub(super) catalog: DuckLakeCatalog,
}

impl ProdGold {
    /// The gold of `prod` that the run of the project at `root`, which publishes to `own`,
    /// copies entries from, with the configuration of `every` environment and the
    /// manifest `prod` they come from; `None` when it
    /// copies none, or `own` is that gold.
    pub(super) fn of(
        (every, prod): (Option<&Configuration>, Option<&MergusManifest>),
        root: &Path,
        own: &DuckLakeCatalog,
    ) -> Option<Self> {
        let storage = prod_gold(every.filter(|_| prod.is_some())?)?;
        let catalog = gold::catalog(root, &storage).ok()?;
        (Path::new(&catalog.metadata) != Path::new(&own.metadata)).then(|| Self {
            location: storage.location.clone(),
            catalog,
        })
    }

    /// Its location in a manifest (MG-REQ-0254.8).
    pub(super) fn at(&self) -> String {
        manifest_location(&self.catalog)
    }

    /// The manifest `prod`, whose tables are all in this gold, with the place it has today
    /// (MG-REQ-0530.2).
    pub(super) fn placed(&self, prod: &MergusManifest) -> MergusManifest {
        placed_today(prod.clone(), &self.catalog)
    }

    /// `previous`, the current manifest of the environment that publishes to `own`, with the
    /// place each gold has today: its tables are in `own` or, copied from the manifest `prod` or
    /// an earlier one, in this gold (MG-REQ-0530.2).
    pub(super) fn place_both(
        &self,
        previous: &mut MergusManifest,
        prod: Option<&MergusManifest>,
        own: &DuckLakeCatalog,
    ) {
        let (here, own) = (self.at(), manifest_location(own));
        let named = |location: &str| {
            let mut tables = prod.into_iter().flat_map(|prod| &prod.tables);
            location == here || tables.any(|table| table.location == location)
        };
        for table in &mut previous.tables {
            let at = table.location.as_str();
            // Both moved together, and `prod` published since: the folders they are in tell which
            // one an old place was.
            let copied = at != own && (named(at) || shared_end(at, &here) > shared_end(at, &own));
            table.location.clone_from(if copied { &here } else { &own });
        }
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
        let attach = sql!(
            "ATTACH ? AS {alias} ({placed}, READ_ONLY)",
            alias = quote_identifier(PROD_ALIAS),
            placed = self.catalog.placed()
        );
        let params = [
            SqlValue::Text(self.at()),
            SqlValue::Text(self.catalog.data_path.clone()),
        ];
        let unreadable = |reason: String| {
            let location = self.location.clone();
            let message = ProdUnreadable { location, reason }.to_string();
            failed(PublicationStep::Tests, "gold", PROD_UNREADABLE, message)
        };
        let mut connection = session.connection();
        connection
            .execute(&attach, &params)
            .map_err(|error| unreadable(placed_elsewhere(&self.catalog, error).to_string()))?;
        for place in places.filter(|place| place.alias == PROD_ALIAS) {
            gold_columns(connection.as_mut(), place, None).map_err(unreadable)?;
        }
        Ok(())
    }
}

/// How many of the last parts of the paths `one` and `other` are the same.
fn shared_end(one: &str, other: &str) -> usize {
    let parts = |path: &str| {
        let parts = path.rsplit(['/', '\\']).map(str::to_owned);
        parts.collect::<Vec<_>>()
    };
    let (one, other) = (parts(one), parts(other));
    one.iter().zip(&other).take_while(|(a, b)| a == b).count()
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

/// The names of `planned` that are in `gold`, the one of `prod`, when `before`, the tables of the
/// current manifest, reads them in the gold published to, and the reverse.
pub(super) fn crossed(
    planned: &[PlanTable],
    before: &[Table],
    gold: Option<&ProdGold>,
) -> BTreeSet<String> {
    let was = |name: &str| {
        let mut before = before.iter();
        before.any(|table| table.name == name && gold.is_some_and(|gold| gold.holds(table)))
    };
    let crossed = planned.iter().filter(|it| it.elsewhere != was(&it.name));
    crossed.map(|table| table.name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    use mergus_adapter::VersionRef;
    use mergus_adapter_ducklake::DuckLakeSession;
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
    use mergus_ports::{
        Database, DatabaseLocation, DuckLakeCatalog, Environment, Extension, FileSystem, PortError,
        sql,
    };

    use super::{GOLD_ALIAS, PROD_ALIAS, Place, ProdGold, Table, crossed};
    use crate::stage6::tables::{PlanTable, Tables};

    /// The entry of `name`, whose table is `physical` at the snapshot 7 of the gold at
    /// `location`.
    fn entry(name: &str, physical: &str, location: &str) -> Table {
        serde_json::from_value(serde_json::json!({
            "name": name, "physical": physical, "level": "B",
            "engine": "ducklake", "location": location, "encrypted": false,
            "live": false, "freshness": {},
            "pin": {"kind": "ducklake_snapshot", "snapshot_id": "7"},
            "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
            "health": {"status": "healthy"},
        }))
        .unwrap()
    }

    /// The table `name` of a plan that does not write it, which keeps `previous`.
    fn kept(name: &str, previous: Option<Table>, elsewhere: bool) -> PlanTable {
        PlanTable {
            model: name.to_owned(),
            name: name.to_owned(),
            physical: [name, "__new"].concat(),
            definition: "d".to_owned(),
            fingerprint: "f".to_owned(),
            rows: None,
            previous,
            copied: elsewhere,
            reused: false,
            elsewhere,
        }
    }

    /// MG-REQ-1202.1: the tokens of a table are compared only while it stays in one gold.
    #[test]
    fn mg_req_1202_1_a_table_that_changes_gold_is_told() {
        let prod = ProdGold {
            location: "gold".to_owned(),
            catalog: DuckLakeCatalog {
                alias: PROD_ALIAS.to_owned(),
                metadata: "/prod.ducklake".to_owned(),
                data_path: "/data/".to_owned(),
            },
        };
        let at = prod.at();
        let before = [
            entry("a", "a", "/own"),
            entry("b", "b", &at),
            entry("c", "c", "/own"),
            entry("d", "d", &at),
        ];
        let planned = [("a", true), ("b", false), ("c", false), ("d", true)];
        let planned = planned.map(|(name, elsewhere)| kept(name, None, elsewhere));
        let told = |gold| crossed(&planned[..], &before, gold);
        assert_eq!(told(Some(&prod)), ["a", "b"].map(str::to_owned).into());
        let own = planned.map(|table| PlanTable {
            elsewhere: false,
            ..table
        });
        assert_eq!(crossed(&own, &before, None), BTreeSet::new());
    }

    /// MG-REQ-0234.3: a table that is not written is read where its entry says.
    #[test]
    fn mg_req_0234_3_a_table_is_read_where_its_entry_is() {
        let own = kept("own", Some(entry("own", "own__old", "/own")), false);
        let copy = kept("copy", Some(entry("copy", "copy__old", "/prod")), true);
        let tables = Tables {
            planned: vec![kept("new", None, false), own, copy],
            kept: Vec::new(),
            levels: BTreeMap::new(),
            crossed: BTreeSet::new(),
            lineage: BTreeMap::new(),
        };
        let place = |name| {
            let place = tables.place(name);
            (place.alias, place.physical, place.pin)
        };
        assert_eq!(place("new"), (GOLD_ALIAS, "new__new", None));
        assert_eq!(place("own"), (GOLD_ALIAS, "own__old", None));
        assert_eq!(place("copy"), (PROD_ALIAS, "copy__old", Some("7")));
        assert_eq!(place("summary"), (GOLD_ALIAS, "summary", None));
    }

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
        let create = sql!("CREATE TABLE mergus_prod_gold.t AS SELECT 1 AS n");
        writer.execute(&create, &[]).unwrap();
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
            sql!("INSERT INTO mergus_prod_gold.t VALUES (2)"),
            sql!("DELETE FROM mergus_prod_gold.t"),
            sql!("DROP TABLE mergus_prod_gold.t"),
            sql!("CREATE TABLE mergus_prod_gold.u AS SELECT 1 AS n"),
        ] {
            let error = session.connection().execute(&write, &[]).unwrap_err();
            assert!(error.to_string().contains("read-only"), "{write}: {error}");
        }
        // One it pins at a snapshot that does not hold it.
        session
            .connection()
            .execute(&sql!("DETACH mergus_prod_gold"), &[])
            .unwrap();
        let missing = prod.attach(&session, [place(Some("0"))].into_iter());
        let error = missing.unwrap_err().to_string();
        assert!(error.contains("the `prod` gold location `gold`"), "{error}");
        assert_eq!(place(Some("0")).at(&VersionRef::new("5")).as_str(), "0");
        assert_eq!(Place::own("t").at(&VersionRef::new("5")).as_str(), "5");
    }
}
