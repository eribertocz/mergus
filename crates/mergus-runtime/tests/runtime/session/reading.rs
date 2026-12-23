//! The commands that read a project and publish nothing.

use std::path::Path;

use mergus_ports::FileSystem;

use super::{Machine, ask, assert_story, flag, option, word};

/// A project of a source, a parameter and three models, one of them gold.
const SHOP: [(&str, &str); 6] = [
    (
        "project.toml",
        "name = \"shop\"\n[parameters]\nleast = 2\n[gold]\nprofile = \"local\"\n\
         location = \"<gold>\"\n",
    ),
    (
        "sources/till.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"till\" }\n\
         [tables.sales]\n",
    ),
    (
        "models/orders.sql",
        "SELECT 1 AS id, 'Lima' AS city UNION ALL SELECT 2, 'Cusco' UNION ALL SELECT 3, 'Puno'\n",
    ),
    (
        "models/cities.sql",
        "WITH large AS (\n  SELECT id, city FROM orders WHERE id >= $least\n)\n\
         SELECT city, count(*) AS n FROM large GROUP BY city\n",
    ),
    ("models/gold/trade/best.sql", "SELECT city FROM cities\n"),
    ("models/arrivals.sql", "SELECT * FROM raw.till__sales\n"),
];

/// The project [`SHOP`] on a machine.
fn shop() -> Machine {
    Machine::new(&SHOP)
}

#[test]
fn mg_req_1345_a_project_is_checked_whole() {
    let mut machine = shop();
    ask!(machine, validate, ValidateRequest);
    ask!(
        machine,
        validate,
        ValidateRequest,
        option("--env", "staging")
    );
    let source = "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"till\" }\n\
                  [tables.sales]\nincremental = \"at\"\n";
    machine.write("sources/till.toml", source);
    ask!(machine, validate, ValidateRequest);
    machine.write("models/orders.sql", "SELECT id FROM nothing\n");
    machine.write("sources/till.toml", "kind = \"databse\"\n");
    ask!(machine, validate, ValidateRequest);
    machine
        .files
        .remove_file(Path::new("/work/shop/project.toml"))
        .unwrap();
    ask!(machine, validate, ValidateRequest);
    assert_story!(machine, "validate");
}

#[test]
fn mg_req_1305_the_models_are_listed_with_why() {
    let mut machine = shop();
    ask!(machine, ls, LsRequest);
    ask!(
        machine,
        ls,
        LsRequest,
        word("+best"),
        option("--exclude", "orders")
    );
    ask!(machine, ls, LsRequest, flag("--parameters"));
    ask!(machine, ls, LsRequest, word("bets"));
    ask!(machine, ls, LsRequest, word("tag:"));
    assert_story!(machine, "ls");
}

#[test]
fn mg_req_1310_a_code_and_a_model_are_explained() {
    let mut machine = shop();
    ask!(machine, explain, ExplainRequest, word("cities"));
    ask!(machine, explain, ExplainRequest, word("MG-1301"));
    ask!(machine, explain, ExplainRequest, word("MG-9999"));
    ask!(machine, explain, ExplainRequest, word("MG-1399"));
    ask!(machine, explain, ExplainRequest, word("MG-130"));
    ask!(machine, explain, ExplainRequest, word("citis"));
    ask!(machine, schema, SchemaRequest, word("explain"));
    assert_story!(machine, "explain");
}

#[test]
fn mg_req_0746_a_plan_is_written_and_nothing_runs() {
    let mut machine = shop();
    ask!(machine, plan, PlanRequest, word("+best"));
    ask!(machine, plan, PlanRequest, word("best"));
    ask!(machine, plan, PlanRequest, word("nothing"));
    machine.cancelled = true;
    ask!(
        machine,
        plan,
        PlanRequest,
        word("orders"),
        option("--max-parallel", "2")
    );
    assert_story!(machine, "plan");
}

#[test]
fn mg_req_0680_the_rows_of_a_step_are_shown() {
    let mut machine = shop();
    ask!(machine, preview, PreviewRequest, word("cities"));
    ask!(
        machine,
        preview,
        PreviewRequest,
        word("cities"),
        option("--step", "large"),
        option("--param", "least=1"),
        option("--limit", "1"),
        option("--offset", "1")
    );
    ask!(
        machine,
        preview,
        PreviewRequest,
        word("cities"),
        option("--step", "larg")
    );
    ask!(
        machine,
        preview,
        PreviewRequest,
        word("cities"),
        option("--param", "most=1")
    );
    ask!(machine, preview, PreviewRequest, word("citis"));
    machine.cancelled = true;
    ask!(machine, preview, PreviewRequest, word("orders"));
    assert_story!(machine, "preview");
}

#[test]
fn mg_req_0683_the_python_of_the_project_is_managed() {
    let mut machine = shop();
    ask!(machine, python_status, PythonStatusRequest);
    ask!(machine, python_install, PythonInstallRequest);
    ask!(machine, python_status, PythonStatusRequest);
    ask!(machine, python_remove, PythonRemoveRequest);
    ask!(machine, python_remove, PythonRemoveRequest);
    assert_story!(machine, "python");
}

#[test]
fn mg_req_1229_an_environment_that_never_published_has_nothing_to_show() {
    let mut machine = shop();
    ask!(machine, status, StatusRequest);
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("best"),
        flag("--upstream")
    );
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("best.city"),
        flag("--downstream")
    );
    ask!(machine, why, WhyRequest, word("best"));
    ask!(
        machine,
        audit,
        AuditRequest,
        word("trade.best"),
        option("--at", "2026-11-22T12:00:00Z")
    );
    ask!(
        machine,
        audit,
        AuditRequest,
        word("verify"),
        option("--at", "2026-11-22T12:00:00Z")
    );
    ask!(machine, audit_verify, AuditVerifyRequest);
    ask!(machine, diff, DiffRequest, word("prod"), word("staging"));
    ask!(
        machine,
        rollback,
        RollbackRequest,
        word("prod"),
        flag("--yes")
    );
    ask!(machine, run_status, RunStatusRequest, word("nothing"));
    assert_story!(machine, "never_published");
}

#[test]
fn mg_req_0685_the_saved_models_are_shown_until_ctrl_c() {
    let mut machine = shop();
    machine.cancelled = true;
    ask!(machine, dev, DevRequest);
    ask!(machine, dev, DevRequest, option("--param", "most=1"));
    assert_story!(machine, "dev");
}
