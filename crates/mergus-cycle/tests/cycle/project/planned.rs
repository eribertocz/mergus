//! What is asked of a project, and its plan, with nothing executed.

use super::{Machine, assert_story};

/// A project of four models, one of them gold.
const SHOP: [(&str, &str); 6] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[parameters]\nleast = 2\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 UNION ALL SELECT 3\n",
    ),
    (
        "code/models/large.sql",
        "SELECT id FROM orders WHERE id >= $least\n",
    ),
    (
        "code/models/gold/trade/best.sql",
        "SELECT count(*) AS n FROM large\n",
    ),
    ("code/models/other.sql", "SELECT 7 AS id\n"),
    (
        "code/models/mergus.toml",
        "[orders]\ntags = [\"daily\", \"base\"]\n[other]\ntags = [\"daily\"]\n",
    ),
];

#[test]
fn mg_req_1305_words_select_the_models_and_say_why() {
    let mut machine = Machine::new(&SHOP);
    machine.select(&[], None);
    machine.select(&["+best"], None);
    machine.select(&["orders+"], Some("best"));
    machine.select(&["orders+1"], None);
    machine.select(&["tag:daily", "best"], None);
    machine.select(&["gold.trade"], None);
    machine.select(&["changed"], None);
    machine.run(&["orders"]);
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
    machine.write("code/models/other.sql", "SELECT id FROM raw.erp__sales\n");
    machine.select(&["source:erp"], None);
    machine.select(&["source:erq"], None);
    machine.select(&["+"], None);
    assert_story!(machine, "selected");
}

#[test]
fn mg_req_0717_a_plan_joins_what_a_model_needs() {
    let mut machine = Machine::new(&SHOP);
    machine.plan(&["best"]);
    machine.check();
    machine.run(&["+best"]);
    machine.plan(&["best"]);
    machine.write("code/models/orders.sql", "SELECT 5 AS id\n");
    machine.plan(&["large"]);
    machine.plan(&["best"]);
    assert_story!(machine, "planned");
}

#[test]
fn mg_req_0702_a_project_that_cannot_run_is_refused_before_it_starts() {
    let mut machine = Machine::new(&SHOP);
    // A type no run carries.
    machine.write("code/models/other.sql", "SELECT {'a': 1}::VARIANT AS odd\n");
    machine.plan(&["other"]);
    machine.check();
    machine.run(&["other"]);
    // A refresh that cannot be planned.
    machine.write("code/models/other.sql", "SELECT 7 AS id\n");
    machine.write(
        "code/models/mergus.toml",
        "[orders]\nrefresh = \"incremental\"\n[other]\nrefresh = \"incremental\"\n",
    );
    machine.plan(&["orders"]);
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
    machine.write("code/models/sub/orders.sql", "SELECT 1 AS id\n");
    machine.write("code/models/Bad Name.sql", "SELECT 1 AS id\n");
    machine.check();
    assert_story!(machine, "refused");
}

/// A plan that executes nothing stops at personal data that reaches gold; a published model
/// without a result is a warning of it (MG-REQ-0717.3).
#[test]
fn mg_req_1036_a_plan_stops_at_personal_data() {
    let mut machine = Machine::new(&SHOP);
    machine.write("code/models/report.sql", "SELECT n FROM best\n");
    machine.plan(&["report"]);
    machine.run(&["+report"]);
    machine.plan(&["report"]);
    // So is one that only a test of what it computes names.
    machine.write(
        "code/models/mergus.toml",
        "[other]\nchecks = { relationship = { id = \"best.n\" } }\n",
    );
    machine.write("code/models/large.sql", "SELECT id FROM orders\n");
    machine.plan(&["other"]);
    machine.write(
        "code/sources/erp.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/erp.duckdb\"\n\
         [tables.customers]\nkey = \"id\"\n[pii]\n\
         \"customers.email\" = { allow = true, reason = \"support\" }\n",
    );
    machine.write(
        "code/models/gold/trade/best.sql",
        "SELECT email AS n FROM raw.erp__customers\n",
    );
    machine.plan(&["best"]);
    machine.check();
    assert_story!(machine, "gated");
}
