//! Stages 1 to 5, and what they say.

use arrow::ipc::reader::FileReader;
use mergus_adapter::{StorageAdapter as _, WriteMode};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, StoredRow, store_catalog};
use mergus_cycle::{Asked, StepRequest, plan_run};
use mergus_ports::{Clock as _, FileSystem as _};
use mergus_sim::SimKeychain;

use super::{Machine, assert_story};

/// A project of a seed, a source and the models that read them.
pub(super) const SHOP: [(&str, &str); 15] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/raw\"\n[environments.dev-ana]\n\
         [seeds.codes]\ncolumns = { id = \"BIGINT\", city = \"VARCHAR\" }\n",
    ),
    ("code/seeds/codes.csv", "id,city\n1,Lima\n2,Cusco\n"),
    (
        "code/sources/till.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/till.duckdb\"\n\n\
         [tables.sales]\nkey = \"id\"\n",
    ),
    (
        "code/sources/sales.model.yaml",
        "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64, amount: int64}\n",
    ),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ninputs: {sales: raw.sales}\n\
         code: {duckdb: orders.sql}\ncolumns: {id: int64, amount: int64}\nkey: [id]\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT id, amount FROM sales WHERE id >= 2\n",
    ),
    (
        "code/sources/seed__codes.model.yaml",
        "pauta: 1\nname: raw.seed__codes\nexternal: true\ncolumns: {id: int64, city: string}\n",
    ),
    (
        "code/models/cities.model.yaml",
        "pauta: 1\nname: intermediate.cities\n\
         inputs: {orders: intermediate.orders, seed__codes: raw.seed__codes}\n\
         code: {duckdb: cities.sql}\ncolumns: {city: string, total: \"decimal(38,0)\"}\n",
    ),
    (
        "code/models/cities.sql",
        "SELECT c.city, CAST(sum(o.amount) AS DECIMAL(38, 0)) AS total \
         FROM orders o JOIN seed__codes c USING (id) GROUP BY c.city\n",
    ),
    (
        "code/models/copied.model.yaml",
        "pauta: 1\nname: intermediate.copied\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: copied.sql}\ncolumns: {id: int64, \"1\": int64, Total: int64}\n",
    ),
    (
        "code/models/copied.sql",
        "SELECT id, amount AS \"1\", amount AS \"Total\" FROM orders\n",
    ),
    (
        "code/models/apart.model.yaml",
        "pauta: 1\nname: intermediate.apart\ncode: {duckdb: apart.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/apart.sql", "SELECT 1 AS id\n"),
    (
        "code/models/after.model.yaml",
        "pauta: 1\nname: intermediate.after\ninputs: {apart: intermediate.apart}\n\
         code: {duckdb: after.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/after.sql", "SELECT id FROM apart\n"),
];

/// Runs `statements` on the source.
pub(super) fn sold(machine: &Machine, statements: &[&str]) {
    machine.on_file("till.duckdb", statements);
}

#[test]
fn mg_req_0704_a_run_extracts_computes_and_tests() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    sold(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT)",
            "INSERT INTO sales VALUES (1, 10), (2, 20)",
        ],
    );
    machine.run(&[]);
    machine.plan(&[]);
    machine.run(&["+intermediate.cities"]);
    sold(&machine, &["INSERT INTO sales VALUES (3, 30)"]);
    machine.run(&["+intermediate.cities"]);
    machine.plan(&["intermediate.cities"]);
    assert_story!(machine, "computed");
}

#[test]
fn mg_req_0705_a_run_that_stops_keeps_what_ended() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    machine.write(
        "code/models/apart.sql",
        "SELECT CAST(error('apart') AS INTEGER) AS id\n",
    );
    machine.run(&["intermediate.apart", "intermediate.after"]);
    // Two rows with one value of its `key`.
    let keyed = "pauta: 1\nname: intermediate.apart\ncode: {duckdb: apart.sql}\n\
                 columns: {id: int32}\nkey: [id]\n";
    machine.write("code/models/apart.model.yaml", keyed);
    machine.write(
        "code/models/apart.sql",
        "SELECT 1 AS id UNION ALL SELECT 1\n",
    );
    machine.run(&["intermediate.apart", "intermediate.after"]);
    machine.limits.rows_written = Some(1);
    machine.write(
        "code/models/apart.model.yaml",
        &keyed.replace("key: [id]\n", ""),
    );
    machine.run(&["intermediate.apart"]);
    machine.cancel.cancel();
    machine.run(&["intermediate.after"]);
    assert_story!(machine, "stopped");
}

#[test]
fn mg_req_1205_a_developer_loads_raw_of_their_own() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let orders = StepRequest {
        model: "intermediate.orders",
        step: None,
        offset: 0,
        limit: 10,
        at: None,
    };
    // Nothing was loaded, and the source has no such table.
    machine.preview(&orders);
    sold(&machine, &["CREATE TABLE sale (id BIGINT)"]);
    machine.run(&["+intermediate.orders"]);
    sold(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT)",
            "INSERT INTO sales VALUES (1, 10), (2, 20)",
        ],
    );
    machine.run(&["+intermediate.orders"]);
    machine.preview(&orders);
    machine.env = "dev-ana";
    machine.preview(&orders);
    machine.run(&["+intermediate.orders"]);
    machine.preview(&orders);
    machine.plan(&["intermediate.orders"]);
    assert_story!(machine, "own_raw");
}

/// The columns of raw, as the last load left them, tell the type of a column made from them.
#[test]
fn mg_req_0604_a_type_no_run_carries_is_found_through_raw() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let made = [
        "CREATE TABLE sales (id BIGINT, amount BIGINT)",
        "INSERT INTO sales VALUES (1, 10)",
    ];
    sold(&machine, &made);
    machine.run(&["+intermediate.orders"]);
    machine.write(
        "code/models/apart.model.yaml",
        "pauta: 1\nname: intermediate.apart\ninputs: {sales: raw.sales}\n\
         code: {duckdb: apart.sql}\ncolumns: {odd: json}\n",
    );
    machine.write(
        "code/models/apart.sql",
        "SELECT id::VARIANT AS odd FROM sales\n",
    );
    machine.plan(&["intermediate.apart"]);
    machine.check();
    assert_story!(machine, "carried");
}

/// The source with a label on one of its columns.
const LABELLED: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/till.duckdb\"\n\n\
                  [tables.sales]\nkey = \"id\"\n[pii]\n\
                  \"sales.phone\" = { allow = true, reason = \"support\" }\n";

// size: one project over its loads, one after the other
/// What the loads and the detector of personal data say is in the report of the run, and the
/// examples of a failed test hide the values of a labelled column under the key.
#[test]
fn mg_req_0406_a_run_says_what_its_loads_found() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    sold(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT, phone VARCHAR)",
            "INSERT INTO sales VALUES (1, 10, '1'), (2, 20, '2')",
        ],
    );
    machine.write("code/sources/till.toml", LABELLED);
    machine.write(
        "code/sources/files.toml",
        "kind = \"files\"\nlocation = \"<directory>/files\"\n[tables.notes]\npath = \"*.csv\"\n\
         format = \"csv\"\ncolumns = { id = \"BIGINT\" }\n",
    );
    machine.write(
        "code/sources/notes.model.yaml",
        "pauta: 1\nname: raw.notes\nexternal: true\ncolumns: {id: int64, _load_id: string}\n",
    );
    machine.write(
        "code/models/noted.model.yaml",
        "pauta: 1\nname: intermediate.noted\ninputs: {notes: raw.notes}\n\
         code: {duckdb: noted.sql}\ncolumns: {_load_id: string}\n",
    );
    machine.write("code/models/noted.sql", "SELECT _load_id FROM notes\n");
    machine.write(
        "code/sources/sales.model.yaml",
        "pauta: 1\nname: raw.sales\nexternal: true\n\
         columns: {id: int64, amount: int64, phone: {type: string, personal_data: true}}\n",
    );
    machine.write(
        "code/models/apart.model.yaml",
        "pauta: 1\nname: intermediate.apart\ninputs: {sales: raw.sales}\n\
         code: {duckdb: apart.sql}\n\
         columns: {id: int64, phone: {type: string, personal_data: true}, \
         shown: {type: int64, required: true}}\n",
    );
    machine.write(
        "code/models/after.model.yaml",
        &SHOP[13].1.replace("int32", "int64"),
    );
    machine.write(
        "code/models/apart.sql",
        "SELECT id, phone, nullif(id, 1) AS shown FROM sales\n",
    );
    machine
        .files
        .create_dir_all(&machine.directory.join("files"))
        .unwrap();
    // No file matches: nothing is there to read.
    machine.run(&["+intermediate.apart", "+intermediate.noted"]);
    let notes = machine.directory.join("files/notes.csv");
    machine.files.write(&notes, b"id\n1\n").unwrap();
    machine.run(&["+intermediate.apart", "+intermediate.noted"]);
    let key = "k".repeat(32);
    machine.keychain = SimKeychain::with_entries([("mergus", "pii_key", key)]);
    sold(
        &machine,
        &[
            "ALTER TABLE sales ADD COLUMN email VARCHAR",
            "ALTER TABLE sales ADD COLUMN note VARCHAR",
            "INSERT INTO sales SELECT i, i, i, 'ana' || i || '@shop.example', 'n' \
             FROM range(3, 60) AS r(i)",
        ],
    );
    machine.run(&["+intermediate.apart", "+intermediate.noted"]);
    assert_story!(machine, "found");
}

impl Machine {
    /// Keeps in the store the results that work holds, as a publication does.
    fn store_results(&self) {
        let view = self.view().unwrap();
        let asked = Asked::of(&self.ports(), &view, &[], None).unwrap();
        let plan = plan_run(&self.ports(), &view, asked).unwrap().plan;
        let lake = store_catalog(&view.every.warehouse(&self.root()), None).unwrap();
        let mut store = DuckLakeAdapter::open(&self.database, &lake, self.clock.clone()).unwrap();
        let mut beside = Beside::default();
        for step in &plan.document().steps {
            let candidate = self.work().join("candidates").join(&step.fingerprint);
            let rows = self.files.open(&candidate.join("result.arrow")).unwrap();
            let row = StoredRow {
                shape: String::new(),
                physical: plan.table(&step.model).unwrap(),
                model: step.model.clone(),
                fingerprint: step.fingerprint.clone(),
                environment: self.env.to_owned(),
                written_at: self.clock.now(),
            };
            let rows = Box::new(FileReader::try_new(rows, None).unwrap());
            store.write(&row.table(), WriteMode::Replace, rows).unwrap();
            beside.stored.push(row);
        }
        store.beside(beside);
        store.commit().unwrap();
    }
}

/// A model that the store holds is not computed again when work holds no result of it, and a
/// table that no manifest names yet is published from there.
#[test]
fn mg_req_0531_2_a_stored_result_is_not_computed_again() {
    let mut machine = Machine::new(&[
        SHOP[0],
        SHOP[1],
        (
            "code/sources/seed__codes.model.yaml",
            "pauta: 1\nname: raw.seed__codes\nexternal: true\ncolumns: {id: int64, city: string}\n",
        ),
        (
            "code/models/cities.model.yaml",
            "pauta: 1\nname: intermediate.cities\ninputs: {seed__codes: raw.seed__codes}\n\
             code: {duckdb: cities.sql}\ncolumns: {id: int64, city: string}\n",
        ),
        (
            "code/models/cities.sql",
            "SELECT id, city FROM seed__codes\n",
        ),
        (
            "code/models/gold/shop/codes.model.yaml",
            "pauta: 1\nname: gold.shop.codes\ninputs: {seed__codes: raw.seed__codes}\n\
             code: {duckdb: codes.sql}\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/gold/shop/codes.sql",
            "SELECT id FROM seed__codes\n",
        ),
    ]);
    if !machine.has_ducklake() {
        return;
    }
    machine.run(&[]);
    machine.store_results();
    let work = machine.work().join("candidates");
    machine.files.remove_dir_all(&work).unwrap();
    machine.run(&[]);
    assert_story!(machine, "stored");
}

/// A check looks for its values in a table that the model does not read: one that is not published
/// joins the run, and the values of raw are copied once.
#[test]
fn mg_req_0808_a_check_names_tables_that_its_model_does_not_read() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    sold(
        &machine,
        &[
            "CREATE TABLE sales AS SELECT 2::BIGINT AS id, 2::BIGINT AS amount",
            "INSERT INTO sales VALUES (1, 2)",
        ],
    );
    let apart = "pauta: 1\nname: intermediate.apart\ncode: {duckdb: apart.sql}\n\
         columns: {id: int32}\nchecks:\n  \
         - {type: reference, columns: [id], to: {table: raw.sales, columns: [amount]}}\n  \
         - {type: reference, columns: [id], to: {table: intermediate.orders, columns: [id]}}\n";
    machine.write("code/models/apart.model.yaml", apart);
    machine.write("code/models/apart.sql", "SELECT 2 AS id\n");
    machine.run(&["intermediate.apart"]);
    // Only raw lacks this one.
    machine.write(
        "code/models/orders.sql",
        "SELECT id + 1 AS id, amount FROM sales\n",
    );
    machine.write("code/models/apart.sql", "SELECT 3 AS id\n");
    machine.run(&["intermediate.apart"]);
    assert_story!(machine, "referenced");
}
