//! Tests of the place each gold table is read at.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::DuckLakeSession;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, Extension, FileSystem, PortError, sql,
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
