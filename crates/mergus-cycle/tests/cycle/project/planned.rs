//! What is asked of a project, and its plan, with nothing executed.

use mergus_cycle::{Asked, CyclePorts, plan_run};

use super::{Machine, assert_story};

/// A project of four models, one of them gold.
const SHOP: [(&str, &str); 9] = [
    ("code/project.toml", "name = \"shop\"\n"),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 UNION ALL SELECT 3\n",
    ),
    (
        "code/models/large.model.yaml",
        "pauta: 1\nname: intermediate.large\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: large.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/large.sql",
        "SELECT id FROM orders WHERE id >= 2\n",
    ),
    (
        "code/models/gold/trade/best.model.yaml",
        "pauta: 1\nname: gold.trade.best\ninputs: {large: intermediate.large}\n\
         code: {duckdb: best.sql}\ncolumns: {\"n\": int64}\n",
    ),
    (
        "code/models/gold/trade/best.sql",
        "SELECT count(*) AS n FROM large\n",
    ),
    (
        "code/models/other.model.yaml",
        "pauta: 1\nname: intermediate.other\ncode: {duckdb: other.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/other.sql", "SELECT 7 AS id\n"),
];

#[test]
fn mg_req_1305_words_select_the_models_and_say_why() {
    let mut machine = Machine::new(&SHOP);
    for (at, tagged) in [(1, "orders"), (7, "other")] {
        let declared = [SHOP[at].1, "tags: [daily]\n"].concat();
        machine.write(&format!("code/models/{tagged}.model.yaml"), &declared);
    }
    machine.select(&[], None);
    machine.select(&["+gold.trade.best"], None);
    machine.select(&["intermediate.orders+"], Some("gold.trade.best"));
    machine.select(&["intermediate.orders+1"], None);
    machine.select(&["tag:daily", "gold.trade.best"], None);
    machine.select(&["gold.trade"], None);
    machine.select(&["changed"], None);
    machine.run(&["intermediate.orders"]);
    machine.select(&["changed"], None);
    machine.select(&["changed+"], Some("tag:daily"));
    machine.select(&["odrers"], None);
    machine.select(&["tag:dayly"], None);
    machine.select(&["tag:"], None);
    machine.select(&["path:code/models/orders.sql"], None);
    machine.select(&["path:code/models/gold/"], None);
    machine.select(&["path:code/models/gol"], None);
    machine.select(&["source:erp"], None);
    machine.write(
        "code/sources/erp.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/erp.duckdb\"\n\
         [tables.sales]\nkey = \"id\"\n",
    );
    machine.write(
        "code/sources/sales.model.yaml",
        "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64}\n",
    );
    machine.write(
        "code/models/other.model.yaml",
        "pauta: 1\nname: intermediate.other\ninputs: {sales: raw.sales}\n\
         code: {duckdb: other.sql}\ncolumns: {id: int64}\ntags: [daily]\n",
    );
    machine.write("code/models/other.sql", "SELECT id FROM sales\n");
    machine.select(&["source:erp"], None);
    machine.select(&["source:erq"], None);
    machine.select(&["+"], None);
    assert_story!(machine, "selected");
}

/// MG-REQ-0757.1: a connection by its name loads its tables, and no other's.
#[test]
fn mg_req_0757_1_the_tables_of_a_connection_are_loaded_by_its_name() {
    let machine = Machine::new(&SHOP);
    for (source, table, sql) in [
        ("erp", "sales", "SELECT id FROM sales\n"),
        ("bank", "moves", "SELECT id FROM moves\n"),
    ] {
        let connection = format!(
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/{source}.duckdb\"\n\
             [tables.{table}]\nkey = \"id\"\n"
        );
        machine.write(&format!("code/sources/{source}.toml"), &connection);
        let declared =
            format!("pauta: 1\nname: raw.{table}\nexternal: true\ncolumns: {{id: int64}}\n");
        machine.write(&format!("code/sources/{table}.model.yaml"), &declared);
        let read = format!(
            "pauta: 1\nname: intermediate.of_{table}\ninputs: {{{table}: raw.{table}}}\n\
             code: {{duckdb: of_{table}.sql}}\ncolumns: {{id: int64}}\n"
        );
        machine.write(&format!("code/models/of_{table}.model.yaml"), &read);
        machine.write(&format!("code/models/of_{table}.sql"), sql);
    }
    let raw = |word: &str| {
        let asked = Asked::of(&machine.ports(), &machine.view().unwrap(), &[word], None);
        asked.unwrap().raw.unwrap()
    };
    assert_eq!(raw("source:erp"), ["raw.sales".to_owned()].into());
    assert_eq!(raw("source:bank"), ["raw.moves".to_owned()].into());
}

/// MG-REQ-0711.2: a project that loaded nothing is planned without a database as with one, with
/// the hash of each seed.
#[test]
fn mg_req_0711_2_a_plan_before_a_load_needs_no_database() {
    let machine = Machine::new(&super::computed::SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let view = machine.view().unwrap();
    let prints = |ports: &CyclePorts<'_>| {
        let asked = Asked::of(ports, &view, &["+intermediate.cities"], None).unwrap();
        let planned = plan_run(ports, &view, asked).unwrap();
        let steps = planned.plan.document().steps.iter();
        steps
            .map(|step| (step.model.clone(), step.fingerprint.clone()))
            .collect::<Vec<_>>()
    };
    let without = CyclePorts {
        database: None,
        ..machine.ports()
    };
    assert_eq!(prints(&without), prints(&machine.ports()));
}

#[test]
fn mg_req_0717_a_plan_joins_what_a_model_needs() {
    let mut machine = Machine::new(&SHOP);
    machine.plan(&["gold.trade.best"]);
    machine.check();
    machine.run(&["+gold.trade.best"]);
    machine.plan(&["gold.trade.best"]);
    machine.write("code/models/orders.sql", "SELECT 5 AS id\n");
    machine.plan(&["intermediate.large"]);
    machine.plan(&["gold.trade.best"]);
    assert_story!(machine, "planned");
}

// size: one table: each project that is refused, and why
#[test]
fn mg_req_0702_a_project_that_cannot_run_is_refused_before_it_starts() {
    let mut machine = Machine::new(&SHOP);
    // A type no run carries.
    machine.write(
        "code/models/other.model.yaml",
        "pauta: 1\nname: intermediate.other\ncode: {duckdb: other.sql}\n\
         columns: {odd: json}\n",
    );
    machine.write("code/models/other.sql", "SELECT {'a': 1}::VARIANT AS odd\n");
    machine.plan(&["intermediate.other"]);
    machine.check();
    machine.run(&["intermediate.other"]);
    // An option of a former version, which the declaration says now.
    machine.write(
        "code/models/other.model.yaml",
        "pauta: 1\nname: intermediate.other\ncode: {duckdb: other.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/other.sql", "SELECT 7 AS id\n");
    machine.write(
        "code/models/mergus.toml",
        "[orders]\nrefresh = \"incremental\"\n[other]\nrefresh = \"incremental\"\n",
    );
    machine.plan(&["intermediate.orders"]);
    machine.check();
    // An environment that is not declared.
    machine.write("code/models/mergus.toml", "");
    machine.env = "staging";
    machine.check();
    // A secret written where its name goes.
    machine.env = "prod";
    machine.write(
        "code/sources/crm.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\", kind = 1 }\n\
         [tables.customers]\n",
    );
    machine.check();
    machine.write(
        "code/sources/crm.toml",
        "kind = \"files\"\nlocation = \".\"\n",
    );
    // Problems of the files, all at once.
    machine.write("code/models/mergus.toml", "[others]\ntags = [\"daily\"]\n");
    machine.write("code/models/other.sql", "SELECT id FROM odrers\n");
    machine.check();
    machine.write(
        "code/models/sub/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/sub/orders.sql", "SELECT 1 AS id\n");
    machine.write(
        "code/models/Bad.model.yaml",
        "pauta: 1\nname: intermediate.Bad/Name\ncode: {duckdb: Bad.sql}\n\
         columns: {id: int32}\n",
    );
    machine.write("code/models/Bad.sql", "SELECT 1 AS id\n");
    machine.check();
    assert_story!(machine, "refused");
}

/// A plan that executes nothing stops at personal data that reaches gold; a published model
/// without a result is a warning of it (MG-REQ-0717.3).
#[test]
fn mg_req_1036_a_plan_stops_at_personal_data() {
    let mut machine = Machine::new(&SHOP);
    machine.write(
        "code/models/report.model.yaml",
        "pauta: 1\nname: intermediate.report\ninputs: {best: gold.trade.best}\n\
         code: {duckdb: report.sql}\ncolumns: {\"n\": int64}\n",
    );
    machine.write("code/models/report.sql", "SELECT n FROM best\n");
    machine.plan(&["intermediate.report"]);
    machine.run(&["+intermediate.report"]);
    machine.plan(&["intermediate.report"]);
    // So is one that another model reads.
    machine.write(
        "code/models/other.model.yaml",
        "pauta: 1\nname: intermediate.other\ninputs: {best: gold.trade.best}\n\
         code: {duckdb: other.sql}\ncolumns: {\"n\": int64}\n",
    );
    machine.write("code/models/other.sql", "SELECT n FROM best\n");
    machine.write("code/models/large.sql", "SELECT id FROM orders\n");
    machine.plan(&["intermediate.other"]);
    machine.write(
        "code/sources/erp.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/erp.duckdb\"\n\
         [tables.customers]\nkey = \"id\"\n[pii]\n\
         \"customers.email\" = { allow = true, reason = \"support\" }\n",
    );
    machine.write(
        "code/sources/customers.model.yaml",
        "pauta: 1\nname: raw.customers\nexternal: true\n\
         columns: {email: {type: string, personal_data: true}}\n",
    );
    machine.write(
        "code/models/gold/trade/best.model.yaml",
        "pauta: 1\nname: gold.trade.best\ninputs: {customers: raw.customers}\n\
         code: {duckdb: best.sql}\ncolumns: {\"n\": string}\n",
    );
    machine.write(
        "code/models/gold/trade/best.sql",
        "SELECT email AS n FROM customers\n",
    );
    machine.write(
        "code/models/report.model.yaml",
        "pauta: 1\nname: intermediate.report\ninputs: {best: gold.trade.best}\n\
         code: {duckdb: report.sql}\ncolumns: {\"n\": string}\n",
    );
    machine.plan(&["gold.trade.best"]);
    machine.check();
    assert_story!(machine, "gated");
}
