//! The names of a store (MG-REQ-0532.5, MG-REQ-0544.1): a table of a person is not touched, and a
//! promotion and a rollback give the tables of a manifest theirs.

use std::path::Path;

use mergus_adapter_ducklake::store_catalog;
use mergus_catalog::ManifestId;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{CycleError, move_names};
use mergus_ports::{
    Database as _, DatabaseLocation, DuckLakeAccess, FileSystem as _, SqlText, sql,
};
use mergus_project::PROD;
use mergus_publish::published_in;

use super::Machine;
use super::shared::SHOP;

/// A project with a published table and a seed, and a store that `prod` and `staging` do not share.
const NAMED: [(&str, &str); 7] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[seeds.codes]\ncolumns = { id = \"BIGINT\" }\n\
         [environments.staging]\nwarehouse = { location = \"<directory>/staging\" }\n",
    ),
    ("code/seeds/codes.csv", "id\n7\n"),
    (
        "code/sources/seed__codes.model.yaml",
        "pauta: 1\nname: raw.seed__codes\nexternal: true\ncolumns: {id: int64}\n",
    ),
    (
        "code/models/reads.model.yaml",
        "pauta: 1\nname: intermediate.reads\ninputs: {seed__codes: raw.seed__codes}\n\
         code: {duckdb: reads.sql}\ncolumns: {id: int64}\n",
    ),
    ("code/models/reads.sql", "SELECT id FROM seed__codes\n"),
    (
        "code/models/gold/shop/sales.model.yaml",
        "pauta: 1\nname: gold.shop.sales\ncode: {duckdb: sales.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/gold/shop/sales.sql", "SELECT 1 AS id\n"),
];

impl Machine {
    /// Runs `statements` on the store of `environment`.
    fn in_store(&self, environment: &str, statements: &[SqlText]) {
        let every = self.view().unwrap().every;
        let seen = every.for_environment(environment).unwrap();
        let lake = store_catalog(&seen.warehouse(&self.root()), None).unwrap();
        let data = Path::new(&lake.data_path);
        self.files.create_dir_all(data).unwrap();
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        session
            .attach_ducklake(&lake, &DuckLakeAccess::default())
            .unwrap();
        for statement in statements {
            session.execute(statement, &[]).unwrap();
        }
    }
}

#[test]
fn mg_req_0532_5_a_name_that_a_person_took_is_refused() {
    let mut machine = Machine::new(&NAMED);
    if !machine.has_ducklake() {
        return;
    }
    // What Mergus made has the names of the project: a load, one that stopped, and a view.
    let made = [
        sql!("CREATE SCHEMA mergus_store.raw"),
        sql!("CREATE SCHEMA mergus_store.gold"),
        sql!(
            "CREATE TABLE mergus_store.raw.seed__codes AS \
             SELECT 7 AS id, 'a' AS _load_id, now() AS _extracted_at"
        ),
        sql!("CREATE TABLE mergus_store.gold.\"shop.sales__0a1b\" AS SELECT 1 AS id"),
        sql!(
            "CREATE VIEW mergus_store.gold.\"shop.sales\" AS \
             SELECT * FROM mergus_store.gold.\"shop.sales__0a1b\""
        ),
        sql!("CREATE TABLE mergus_store.gold.targets AS SELECT 1 AS id"),
    ];
    machine.in_store(PROD, &made);
    assert_eq!(machine.refused(), []);
    let taken = [
        sql!("DROP TABLE mergus_store.raw.seed__codes"),
        sql!("CREATE TABLE mergus_store.raw.seed__codes AS SELECT 7 AS id, 'a' AS _load_id"),
        sql!("DROP VIEW mergus_store.gold.\"shop.sales\""),
        sql!("CREATE VIEW mergus_store.gold.\"shop.sales\" AS SELECT 9 AS id"),
    ];
    machine.in_store(PROD, &taken);
    let refused = machine.refused();
    let codes: Vec<_> = refused.iter().map(|(code, _)| code.as_str()).collect();
    assert_eq!(codes, ["MG-0517", "MG-0517"], "{refused:?}");
    assert!(refused[0].1.contains("gold.shop.sales"), "{refused:?}");
    assert!(refused[1].1.contains("raw.seed__codes"), "{refused:?}");
    machine.in_store(
        PROD,
        &[
            sql!("DROP VIEW mergus_store.gold.\"shop.sales\""),
            sql!("CREATE TABLE mergus_store.gold.\"shop.sales\" AS SELECT 9 AS id"),
        ],
    );
    assert_eq!(machine.refused().len(), 2);
    // A run of `staging` writes in its own store, and only reads that of `prod`.
    machine.env = "staging";
    machine.in_store("staging", &[sql!("CREATE SCHEMA mergus_store.gold")]);
    assert_eq!(machine.refused(), []);
}

#[test]
fn mg_req_0544_1_the_names_of_a_store_follow_a_manifest() {
    let machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let view = machine.view().unwrap();
    let root = machine.root();
    let of = (root.as_path(), &view.every);
    machine.publish(&[(
        "gold.trade.orders",
        "SELECT i::INTEGER AS id FROM range(1, 4) AS r(i)",
    )]);
    let ports = machine.ports();
    let id = ManifestId::parse("00f067aa0ba902b7a3ce929d0e0e4736").unwrap();
    let published = published_in(&machine.files, &view.every.warehouse(&root));
    let bytes = published.read_manifest(&id).unwrap();
    let mut manifest: MergusManifest = serde_json::from_slice(&bytes).unwrap();
    for table in &mut manifest.tables {
        table.data_version = Some("2".to_owned());
    }
    let error = move_names(&ports, None, of, &manifest).unwrap_err();
    assert_eq!(error, CycleError::NoDatabase);
    move_names(&ports, Some(&machine.database), of, &manifest).unwrap();
    let lake = store_catalog(&view.every.warehouse(&root), None).unwrap();
    let mut session = machine
        .database
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    session
        .attach_ducklake(&lake, &DuckLakeAccess::default())
        .unwrap();
    let named = sql!("SELECT id FROM mergus_store.gold.\"trade.orders\"");
    let rows = session.query_arrow(&named, &[]).unwrap();
    // Those of the version it pins: a later one has them twice.
    assert_eq!(rows.iter().map(|batch| batch.num_rows()).sum::<usize>(), 3);

    // Without a store there is no name to move.
    let empty = Machine::new(&SHOP);
    let root = empty.root();
    let every = empty.view().unwrap().every;
    move_names(&empty.ports(), None, (&root, &every), &manifest).unwrap();
}
