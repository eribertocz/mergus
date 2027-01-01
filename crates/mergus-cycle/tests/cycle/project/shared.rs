//! An environment that shares what `prod` published (MG-REQ-1202, MG-REQ-1203).

use mergus_adapter_ducklake::{manifest_location, qualified_table, store_catalog};
use mergus_catalog::{CatalogStore, Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{Asked, ProjectView, StepRequest, check_run, plan_run, publishes};
use mergus_plan::{Backfill, physical_name};
use mergus_ports::{
    Database as _, DatabaseLocation, FileSystem as _, SqlText, Timestamp, quote_qualified, sql,
};
use mergus_project::{Effective, Origin, Setting};
use serde_json::{Value, json};

use super::story::shown;
use super::{Machine, START, assert_story};

/// A project of two published tables, one read by the other, and one by day, whose environment
/// `staging` has a store of its own.
pub(super) const SHOP: [(&str, &str); 7] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/gold\"\n\
         [environments.staging]\n\
         warehouse = { location = \"<directory>/staging\" }\n\
         [environments.dev-ana]\n",
    ),
    ("code/ossie/latest", "sales.yaml\n"),
    ("code/ossie/sales.yaml", "model: sales\n"),
    (
        "code/models/gold/trade/orders.model.yaml",
        "pauta: 1\nname: gold.trade.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/gold/trade/orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 UNION ALL SELECT 3\n",
    ),
    (
        "code/models/gold/trade/daily.model.yaml",
        "pauta: 1\nname: gold.trade.daily\ncode: {duckdb: daily.sql}\n\
         columns: {sold_at: date, \"n\": int32}\n",
    ),
    (
        "code/models/gold/trade/daily.sql",
        "SELECT DATE '2026-01-02' AS sold_at, 1 AS n\n",
    ),
];

impl Machine {
    /// Publishes to `prod` a manifest of `tables`, each a model as the project defines it now and
    /// the query of its rows, in the store of `prod` when it has DuckLake.
    pub(super) fn publish(&self, tables: &[(&str, &str)]) {
        self.publish_as(&self.view().unwrap(), tables);
    }

    /// [`Self::publish`], with each model as `view` defines it.
    fn publish_as(&self, view: &ProjectView, tables: &[(&str, &str)]) {
        let asked = Asked::of(&self.ports(), view, &[], None).unwrap();
        let plan = plan_run(&self.ports(), view, asked).unwrap().plan;
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        let lake = store_catalog(&view.every.warehouse(&self.root()), None).unwrap();
        let location = manifest_location(&lake);
        if self.has_ducklake() {
            let data = std::path::Path::new(&lake.data_path);
            self.files.create_dir_all(data).unwrap();
            session
                .attach_ducklake(&lake, &mergus_ports::DuckLakeAccess::default())
                .unwrap();
            let schema = quote_qualified(&[&lake.alias, "gold"]);
            let make = sql!("CREATE SCHEMA IF NOT EXISTS {schema}", schema);
            session.execute(&make, &[]).unwrap();
        }
        // Each table is one snapshot after that of the catalog.
        let last = tables.len().to_string();
        let mut entries: Vec<Value> = Vec::new();
        for (model, rows) in tables {
            let name = (*model).to_owned();
            let definition = plan.definition(model).unwrap();
            let physical = physical_name(&name, definition);
            if self.has_ducklake() {
                let table = qualified_table(&lake.alias, &physical);
                let rows = SqlText::external(*rows);
                let make = sql!("CREATE TABLE {table} AS {rows}", table, rows);
                session.execute(&make, &[]).unwrap();
            }
            entries.push(json!({
                "name": name, "physical": physical, "definition": definition, "level": "A",
                "engine": "ducklake", "location": location, "encrypted": false, "live": false,
                "freshness": {"data_as_of": "2026-11-22T20:00:00.000Z", "fresh": "1h"},
                "pin": {"kind": "ducklake_snapshot", "snapshot_id": last},
                "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
                "health": {"status": "healthy"},
            }));
        }
        // Later versions, which no manifest names.
        for entry in entries.iter().filter(|_| self.has_ducklake()) {
            let table = qualified_table(&lake.alias, entry["physical"].as_str().unwrap());
            let more = sql!("INSERT INTO {table} SELECT * FROM {table}", table);
            session.execute(&more, &[]).unwrap();
        }
        self.point_to(&entries, (&location, &last));
    }

    /// Points `prod` to a manifest of `tables`, of the snapshot `last` of its store.
    fn point_to(&self, tables: &[Value], (location, last): (&str, &str)) {
        let version = json!({"origin": "ducklake:prod", "snapshot": "1"});
        let manifest: MergusManifest = serde_json::from_value(json!({
            "contract": "mergus_manifest", "contract_version": 1,
            "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "environment": "prod",
            "schema_document_id": version, "state_document_id": version,
            "published_at": "2026-11-22T20:00:00.000Z",
            "readable_until": "2026-11-29T20:00:00.000Z",
            "catalogs": [{"engine": "ducklake", "location": location, "snapshot_id": last}],
            "tables": tables,
            "model_hash": format!("sha256:{:064x}", 1),
            "run_id": format!("{:032x}", 1), "mergus_version": "0.8.0", "hash": "",
        }))
        .unwrap();
        let catalog =
            CatalogStore::local(&self.files, &self.root().join("mergus").join("published"));
        catalog.mark_state().unwrap();
        let publication = Publication {
            schema: Some(b"{}"),
            state: b"{}",
            manifest: &seal(manifest, None).unwrap(),
            moved_at: Timestamp::from_unix_nanos(START),
            clock: self.clock.as_ref(),
        };
        catalog.publish(&publication).unwrap();
    }

    /// Whether a run of every model in its environment publishes.
    fn publishes(&self) -> bool {
        let (view, ports) = (self.view().unwrap(), self.ports());
        let asked = Asked::of(&ports, &view, &[], None).unwrap();
        let planned = plan_run(&ports, &view, asked).unwrap();
        publishes(&view.every, self.env, &planned.plan)
    }

    /// The project with a period of `daily`, which no declaration gives a table yet.
    fn by_day(&self) -> ProjectView {
        let mut view = self.view().unwrap();
        let mut models = view.read.models.iter_mut();
        let daily = models.find(|model| model.options.name == "gold.trade.daily");
        let period = Setting {
            value: json!("date_trunc('day', sold_at)"),
            origin: Origin::Default,
        };
        let options = &mut daily.unwrap().options.options;
        options.insert("partition_by".to_owned(), Effective::Single(period));
        view
    }

    /// The check of a backfill of `daily`.
    fn check_backfill(&self) {
        let given = Ok(self.by_day()).and_then(|view| {
            let ports = self.ports();
            let mut request = Asked::of(&ports, &view, &["gold.trade.daily"], None)?.request;
            let to = request.run_start.unwrap();
            let backfill = Backfill { from: to, to };
            request.backfill = [("gold.trade.daily".to_owned(), backfill)].into();
            check_run(&ports, &view, request)
        });
        self.tell("check a backfill", &shown(given));
    }
}

/// A plan that would write a table of `prod` is refused; one that reuses it is not.
#[test]
fn mg_req_1202_2_no_environment_writes_a_table_of_prod() {
    let mut machine = Machine::new(&SHOP);
    machine.env = "staging";
    machine.check_backfill();
    machine.env = "prod";
    let daily = "SELECT DATE '2026-01-02' AS sold_at, 1 AS n";
    machine.publish_as(&machine.by_day(), &[("gold.trade.daily", daily)]);
    machine.check_backfill();
    machine.env = "staging";
    machine.check();
    machine.check_backfill();
    // Its store is its own, and so is what it computes.
    machine.env = "dev-ana";
    machine.check_backfill();
    assert_story!(machine, "shared");
}

// size: one project: what `prod` published, then the runs that read it
/// A run that shares `prod` reads its pinned tables, for a step or a model left out, and
/// publishes nothing when it computes too.
#[test]
fn mg_req_1203_2_a_run_reads_what_prod_published() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    machine.publish(&[
        (
            "gold.trade.orders",
            "SELECT i::INTEGER AS id FROM range(1, 4) AS r(i)",
        ),
        (
            "gold.trade.daily",
            "SELECT DATE '2026-01-02' AS sold_at, 1 AS n",
        ),
    ]);
    machine.env = "staging";
    machine.run(&[]);
    assert!(machine.publishes());
    machine.write(
        "code/models/gold/trade/large.model.yaml",
        "pauta: 1\nname: gold.trade.large\ninputs: {orders: gold.trade.orders}\n\
         code: {duckdb: large.sql}\ncolumns: {id: int32}\n",
    );
    machine.write(
        "code/models/gold/trade/large.sql",
        "SELECT id FROM orders WHERE id > 1\n",
    );
    machine.write(
        "code/models/gold/trade/apart.model.yaml",
        "pauta: 1\nname: gold.trade.apart\ncode: {duckdb: apart.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/gold/trade/apart.sql", "SELECT 9 AS id\n");
    machine.preview(&StepRequest {
        model: "gold.trade.large",
        step: None,
        offset: 0,
        limit: 10,
        at: None,
    });
    assert!(!machine.publishes());
    machine.run(&[]);
    // It publishes nothing: what it would have published is not read.
    machine.damage_results();
    machine.run(&[]);
    let large = "code/models/gold/trade/large.sql";
    machine.write(large, "SELECT id FROM orders\n");
    machine.run(&["gold.trade.large"]);
    machine.write("code/models/gold/trade/apart.sql", "SELECT 8 AS id\n");
    machine.run(&["gold.trade.apart"]);
    // The damaged result of `apart` is found only once a computed step reads it.
    machine.damage_results();
    machine.write(
        "code/models/gold/trade/large.model.yaml",
        "pauta: 1\nname: gold.trade.large\ninputs: {apart: gold.trade.apart}\n\
         code: {duckdb: large.sql}\ncolumns: {id: int32}\n",
    );
    for rows in [
        "SELECT id + 1 AS id FROM apart\n",
        "SELECT id * 2 AS id FROM apart\n",
    ] {
        machine.write(large, rows);
        machine.run(&[]);
    }
    assert_story!(machine, "reused");
}

/// A result kept in work whose rows are damaged is computed again when the run reads it: for a
/// step, or for the publication.
#[test]
fn mg_req_0707_1_a_damaged_result_is_computed_again() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    machine.run(&[]);
    machine.damage_results();
    machine.run(&[]);
    machine.run(&[]);
    machine.write(
        "code/models/gold/trade/large.model.yaml",
        "pauta: 1\nname: gold.trade.large\ninputs: {orders: gold.trade.orders}\n\
         code: {duckdb: large.sql}\ncolumns: {id: int32}\n",
    );
    machine.write(
        "code/models/gold/trade/large.sql",
        "SELECT id FROM orders WHERE id > 1\n",
    );
    machine.damage_results();
    machine.run(&["gold.trade.large"]);
    // The pointer of the environment cannot be read.
    machine.publish(&[("gold.trade.daily", "SELECT 1 AS n")]);
    let pointer = machine
        .root()
        .join("mergus/published/catalog/envs/prod/latest");
    machine.files.write(&pointer, b"nothing").unwrap();
    machine.run(&[]);
    assert_story!(machine, "damaged");
}
