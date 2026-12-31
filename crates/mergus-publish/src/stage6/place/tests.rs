//! Tests of the place each gold table is read at.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::DuckLakeSession;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, Extension, FileSystem, PortError, sql,
};

use super::{
    MergusManifest, PROD_ALIAS, Place, ProdGold, STORE, SqlCatalog, Table, crossed,
    manifest_location, placed_today,
};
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

/// The gold of `prod` in `catalog`, which errors call `gold`.
fn named(catalog: DuckLakeCatalog) -> ProdGold {
    let name = "gold".to_owned();
    ProdGold {
        store: SqlCatalog {
            catalog,
            name,
            snapshot: None,
        },
    }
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
    let prod = named(DuckLakeCatalog {
        alias: PROD_ALIAS.to_owned(),
        metadata: "/prod.ducklake".to_owned(),
        data_path: "/data/".to_owned(),
        encrypted: false,
        writer: None,
    });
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
    assert_eq!(place("new"), (STORE, "new__new", None));
    assert_eq!(place("own"), (STORE, "own__old", None));
    assert_eq!(place("copy"), (PROD_ALIAS, "copy__old", Some("7")));
    assert_eq!(place("summary"), (STORE, "summary", None));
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
        metadata: root.join("catalog.sqlite").display().to_string(),
        data_path: [root.join("data").to_str().unwrap(), "/"].concat(),
        encrypted: false,
        writer: None,
    };
    writer
        .attach_ducklake(&catalog, &mergus_ports::DuckLakeAccess::default())
        .unwrap();
    let create = sql!("CREATE TABLE mergus_prod_gold.t AS SELECT 1 AS n");
    writer.execute(&create, &[]).unwrap();
    Some((database, named(catalog)))
}

/// MG-REQ-1202.1: nothing of a run of another environment writes to the gold of `prod`.
#[test]
fn mg_req_1202_1_the_gold_of_prod_is_attached_read_only() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/prod-gold");
    let Some((database, prod)) = gold_of_prod(&root) else {
        return;
    };
    let connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let session = DuckLakeSession::on(connection, prod.catalog());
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
    assert!(
        error.contains("`prod`") && error.contains("version 0"),
        "{error}"
    );
    assert_eq!(place(Some("0")).at(&VersionRef::new("5")).as_str(), "0");
    assert_eq!(Place::own("t").at(&VersionRef::new("5")).as_str(), "5");
}

/// A manifest whose tables are at `places`.
fn manifest(places: &[&str]) -> MergusManifest {
    let tables: Vec<Table> = places.iter().map(|at| entry("t", "t", at)).collect();
    let mut manifest: MergusManifest = serde_json::from_value(serde_json::json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "environment": "dev",
        "schema_document_id": {"origin": "ducklake:sales", "snapshot": "1"},
        "state_document_id": {"origin": "ducklake:sales", "snapshot": "1"},
        "published_at": "2026-11-22T20:00:00.000Z",
        "readable_until": "2026-11-29T20:00:00.000Z", "catalogs": [], "tables": [],
        "model_hash": null, "run_id": "0af7651916cd43dd8448eb211c80319c",
        "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap();
    manifest.tables = tables;
    manifest
}

/// MG-REQ-0530.2: each table of the current manifest is in the gold it was in, wherever both are
/// today: in that of `prod` when it is there, when `prod` names its place, or when the folders it
/// is in are more like those of `prod`; and in the one published to otherwise.
#[test]
fn mg_req_0530_2_each_table_is_placed_in_its_gold() {
    let lake = |folder: &str| DuckLakeCatalog {
        alias: PROD_ALIAS.to_owned(),
        metadata: ["/now/", folder, "/catalog.sqlite"].concat(),
        data_path: ["/now/", folder, "/data/"].concat(),
        encrypted: false,
        writer: None,
    };
    let own = lake("dev");
    let gold = named(lake("gold"));
    let (at_prod, at_own) = (gold.at(), manifest_location(&own));
    let old = |folder: &str| at_prod.replace("/now/gold", &["/old/", folder].concat());
    let named = old("named");
    let prod = manifest(&[&named]);
    let mut previous = manifest(&[&at_prod, &named, &old("gold"), &old("dev"), &at_own]);
    gold.place_both(&mut previous, Some(&prod), &own);
    let placed: Vec<&str> = previous
        .tables
        .iter()
        .map(|it| it.location.as_str())
        .collect();
    let (prod, own) = (at_prod.as_str(), at_own.as_str());
    assert_eq!(placed, [prod, prod, prod, own, own]);
}

/// MG-REQ-0530.2, MG-REQ-0254.8: a catalog of a manifest gets the place its gold has today; the
/// entry of an old release, which names no `data_path`, is left as it is in its own place.
#[test]
fn mg_req_0530_2_the_catalogs_of_a_manifest_are_placed() {
    let lake = DuckLakeCatalog {
        alias: STORE.to_owned(),
        metadata: "/now/catalog.sqlite".to_owned(),
        data_path: "/now/data/".to_owned(),
        encrypted: false,
        writer: None,
    };
    let (here, old) = (
        manifest_location(&lake),
        "ducklake:sqlite:/old/catalog.sqlite",
    );
    let data = |location: &str, data_path: Option<&str>| {
        let mut manifest = manifest(&[old]);
        manifest.catalogs = serde_json::from_value(serde_json::json!([{
            "engine": "ducklake", "location": location, "snapshot_id": "1",
        }]))
        .unwrap();
        manifest.catalogs[0].data_path = data_path.map(str::to_owned);
        let placed = placed_today(manifest, &lake);
        assert_eq!(placed.tables[0].location, here);
        assert_eq!(placed.catalogs[0].location, here);
        placed.catalogs[0].data_path.clone()
    };
    let today = Some("/now/data/".to_owned());
    assert_eq!(data(old, None), today);
    assert_eq!(data(old, Some("/old/data/")), today);
    assert_eq!(data(&here, Some("/old/data/")), today);
    assert_eq!(data(&here, None), None);
}
