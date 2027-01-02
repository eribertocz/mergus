//! A change that breaks who reads a table stops a run until a person accepts it (MG-REQ-0668).

use std::collections::BTreeSet;

use mergus_adapter::StorageAdapter as _;
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, StoredRow, store_catalog};
use mergus_ports::{Clock as _, FileSystem as _, sql};

use super::{Machine, assert_story};

/// A project of two tables of gold, and who reads one: two models and a metric.
const SHOP: [(&str, &str); 11] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/raw\"\n\
         [environments.dev-ana]\n[environments.staging]\n",
    ),
    (
        "code/models/sales.model.yaml",
        "pauta: 1\nname: gold.sales\ncode: {duckdb: sales.sql}\n\
         columns: {id: int64, amount: int64}\nkey: [id]\n",
    ),
    (
        "code/models/sales.sql",
        "SELECT 1::BIGINT AS id, 2::BIGINT AS amount\n",
    ),
    (
        "code/models/stock.model.yaml",
        "pauta: 1\nname: gold.stock\ncode: {duckdb: stock.sql}\ncolumns: {id: int64}\n",
    ),
    ("code/models/stock.sql", "SELECT 1::BIGINT AS id\n"),
    (
        "code/models/ids.model.yaml",
        "pauta: 1\nname: intermediate.ids\ninputs: {s: gold.sales}\n\
         code: {duckdb: ids.sql}\ncolumns: {id: int64}\n",
    ),
    ("code/models/ids.sql", "SELECT id FROM s\n"),
    (
        "code/models/amounts.model.yaml",
        "pauta: 1\nname: intermediate.amounts\ninputs: {s: gold.sales}\n\
         code: {duckdb: amounts.sql}\ncolumns: {amount: int64}\n",
    ),
    ("code/models/amounts.sql", "SELECT amount FROM s\n"),
    ("code/ossie/latest", "shop.yaml\n"),
    (
        "code/ossie/shop.yaml",
        "semantic_model:\n  - name: shop\n    datasets:\n      - name: sold\n        \
         source: gold.sales\n        fields:\n          - name: sum\n            expression:\n              \
         dialects: [{dialect: ANSI_SQL, expression: amount}]\n    metrics:\n      - name: income\n        \
         expression:\n          dialects: [{dialect: ANSI_SQL, expression: SUM(sold.sum)}]\n",
    ),
];

impl Machine {
    /// Opens its store to write it.
    fn lake(&self) -> DuckLakeAdapter {
        let view = self.view().unwrap();
        let lake = store_catalog(&view.every.warehouse(&self.root()), None).unwrap();
        self.files
            .create_dir_all(&self.directory.join("raw"))
            .unwrap();
        DuckLakeAdapter::open(&self.database, &lake, self.clock.clone()).unwrap()
    }

    /// Keeps in the store that its environment made each table of gold as it is declared now.
    fn made(&self) {
        let view = self.view().unwrap();
        let gold = ["gold.sales", "gold.stock"].map(|name| {
            let declaration = view.read.declaration(name).unwrap();
            StoredRow {
                shape: declaration.shape().to_text(),
                physical: format!("{}__0a1b2c3d", name.replace("gold.", "")),
                model: name.to_owned(),
                fingerprint: "before".to_owned(),
                environment: self.env.to_owned(),
                written_at: self.clock.now(),
            }
        });
        let mut store = self.lake();
        store.beside(Beside {
            stored: gold.to_vec(),
            ..Beside::default()
        });
        store.commit().unwrap();
    }
}

// size: one story: what stops, what is accepted, and what stops nobody
#[test]
fn mg_req_0668_1_a_run_waits_for_who_accepts() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let sales = |machine: &Machine, columns: &str| {
        let text = SHOP[1].1.replace("{id: int64, amount: int64}", columns);
        machine.write("code/models/sales.model.yaml", &text);
    };
    machine.made();
    // `amount` is read by one of the two that read the table.
    sales(&machine, "{id: int64, amount: int32}");
    machine.write(
        "code/models/stock.model.yaml",
        &SHOP[3].1.replace("id:", "code:"),
    );
    machine.write("code/models/stock.sql", "SELECT 1::BIGINT AS code\n");
    machine.write(
        "code/models/sales.sql",
        "SELECT 1::BIGINT AS id, 2::INTEGER AS amount\n",
    );
    machine.write(
        "code/models/amounts.model.yaml",
        &SHOP[7].1.replace("int64", "int32"),
    );
    machine.run(&["gold.sales"]);
    machine.run(&["gold.sales", "gold.stock"]);
    // What is accepted is the change of that table alone.
    machine.accepted = BTreeSet::from(["gold.sales".to_owned()]);
    machine.run(&["gold.sales", "gold.stock"]);
    machine.run(&["gold.sales"]);
    // `dev-ana` has a store of its own, where nothing was made; `staging` has that of `prod`, and
    // what `prod` made is not its own.
    machine.accepted.clear();
    for env in ["dev-ana", "staging"] {
        machine.env = env;
        machine.run(&["gold.sales"]);
    }
    machine.env = "prod";

    // A table that a person made has the name of one of the project; only `prod` gives names.
    machine.write("code/models/stock.model.yaml", SHOP[3].1);
    machine.write("code/models/stock.sql", SHOP[4].1);
    let lake = machine.lake();
    for statement in [
        sql!("CREATE SCHEMA IF NOT EXISTS mergus_store.gold"),
        sql!("CREATE TABLE mergus_store.gold.Stock AS SELECT 9 AS id"),
    ] {
        let mut session = lake.session().connection();
        session.execute(&statement, &[]).unwrap();
    }
    drop(lake);
    machine.run(&["gold.stock"]);
    machine.env = "staging";
    machine.run(&["gold.stock"]);
    assert_story!(machine, "breaking");
}
