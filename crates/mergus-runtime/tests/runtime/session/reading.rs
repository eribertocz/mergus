//! The commands that read a project and publish nothing.

use std::path::Path;

use mergus_ports::FileSystem;

use super::{Machine, ask, assert_story, files_of, flag, option, word, work};

/// A project of a source, a parameter and three models, one of them gold.
const SHOP: [(&str, &str); 11] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n",
    ),
    (
        "code/sources/till.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"till\" }\n\
         [tables.sales]\n",
    ),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
         columns: {id: int32, city: string}\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1 AS id, 'Lima' AS city UNION ALL SELECT 2, 'Cusco' UNION ALL SELECT 3, 'Puno'\n",
    ),
    (
        "code/models/cities.model.yaml",
        "pauta: 1\nname: intermediate.cities\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: cities.sql}\ncolumns: {city: string, \"n\": int64}\n",
    ),
    (
        "code/models/cities.sql",
        "WITH large AS (\n  SELECT id, city FROM orders WHERE id >= 2\n)\n\
         SELECT city, count(*) AS n FROM large GROUP BY city ORDER BY city\n",
    ),
    (
        "code/models/gold/trade/best.model.yaml",
        "pauta: 1\nname: gold.trade.best\ninputs: {cities: intermediate.cities}\n\
         code: {duckdb: best.sql}\ncolumns: {city: string}\n",
    ),
    (
        "code/models/gold/trade/best.sql",
        "SELECT city FROM cities\n",
    ),
    (
        "code/sources/sales.model.yaml",
        "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64}\n",
    ),
    (
        "code/models/arrivals.model.yaml",
        "pauta: 1\nname: intermediate.arrivals\ninputs: {sales: raw.sales}\n\
         code: {duckdb: arrivals.sql}\ncolumns: {id: int64}\n",
    ),
    ("code/models/arrivals.sql", "SELECT * FROM sales\n"),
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
    machine.write("code/sources/till.toml", source);
    ask!(machine, validate, ValidateRequest);
    machine.write("code/models/orders.sql", "SELECT id FROM nothing\n");
    machine.write("code/sources/till.toml", "kind = \"databse\"\n");
    ask!(machine, validate, ValidateRequest);
    machine
        .files
        .remove_file(Path::new("/work/shop/code/project.toml"))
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
        word("+gold.trade.best"),
        option("--exclude", "intermediate.orders")
    );
    ask!(machine, ls, LsRequest, word("gold.trade.bets"));
    ask!(machine, ls, LsRequest, word("tag:"));
    assert_story!(machine, "ls");
}

#[test]
fn mg_req_1310_a_code_and_a_model_are_explained() {
    let mut machine = shop();
    ask!(
        machine,
        explain,
        ExplainRequest,
        word("intermediate.cities")
    );
    ask!(machine, explain, ExplainRequest, word("MG-1301"));
    ask!(machine, explain, ExplainRequest, word("MG-9999"));
    ask!(machine, explain, ExplainRequest, word("MG-1399"));
    ask!(machine, explain, ExplainRequest, word("MG-130"));
    ask!(machine, explain, ExplainRequest, word("intermediate.citis"));
    ask!(machine, schema, SchemaRequest, word("explain"));
    assert_story!(machine, "explain");
}

#[test]
fn mg_req_0746_a_plan_is_written_and_nothing_runs() {
    let mut machine = shop();
    ask!(machine, plan, PlanRequest, word("+gold.trade.best"));
    ask!(machine, plan, PlanRequest, word("gold.trade.best"));
    ask!(machine, plan, PlanRequest, word("nothing"));
    machine.cancelled = true;
    ask!(
        machine,
        plan,
        PlanRequest,
        word("intermediate.orders"),
        option("--max-parallel", "2")
    );
    assert_story!(machine, "plan");
}

#[test]
fn mg_req_0680_the_rows_of_a_step_are_shown() {
    let mut machine = shop();
    ask!(
        machine,
        preview,
        PreviewRequest,
        word("intermediate.cities")
    );
    ask!(
        machine,
        preview,
        PreviewRequest,
        word("intermediate.cities"),
        option("--step", "intermediate.cities"),
        option("--limit", "1"),
        option("--offset", "1")
    );
    ask!(
        machine,
        preview,
        PreviewRequest,
        word("intermediate.cities"),
        option("--step", "nothing")
    );
    ask!(machine, preview, PreviewRequest, word("intermediate.citis"));
    machine.cancelled = true;
    ask!(
        machine,
        preview,
        PreviewRequest,
        word("intermediate.orders")
    );
    assert_story!(machine, "preview");
}

/// A model in Python that reads another one.
const RATED: &str = "pauta: 1\nname: intermediate.rated\ninputs: {best: gold.trade.best}\n\
                     code: {python: {file: rated.py, function: rated}}\n\
                     columns: {id: int64}\n";

#[test]
fn mg_req_0683_the_python_of_the_project_is_managed() {
    let mut machine = shop();
    ask!(machine, ls, LsRequest);
    machine.write("code/models/rated.model.yaml", RATED);
    machine.write(
        "code/models/rated.py",
        "def rated(best):\n    return best\n",
    );
    // No Python reads the inputs of the model.
    ask!(machine, ls, LsRequest);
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
        word("gold.trade.best"),
        flag("--upstream")
    );
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("gold.trade.best.city"),
        flag("--downstream")
    );
    ask!(machine, why, WhyRequest, word("gold.trade.best"));
    ask!(
        machine,
        audit,
        AuditRequest,
        word("gold.trade.best"),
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
    assert_story!(machine, "dev");
}

#[test]
fn mg_req_1345_what_no_run_can_use_is_found_by_validate() {
    let mut machine = shop();
    // A secret whose file is missing, a column no run carries, and a fresh
    // table that reads no source.
    machine.write(
        "code/sources/crm.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\" }\n\
         [tables.people]\n",
    );
    machine.write(
        "code/models/gold/trade/mergus.toml",
        "[best]\nfresh = \"1 hour\"\n",
    );
    machine.write(
        "code/models/listed.model.yaml",
        "pauta: 1\nname: intermediate.listed\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: listed.sql}\ncolumns: {ids: {list: int32}}\n",
    );
    machine.write("code/models/listed.sql", "SELECT [id] AS ids FROM orders\n");
    ask!(machine, validate, ValidateRequest);
    machine.write(
        "code/sources/till.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { file = \"keys/till\" }\n\
         [tables.sales]\n",
    );
    ask!(machine, validate, ValidateRequest);
    assert_story!(machine, "validate_found");
}

#[test]
fn mg_req_0432_a_plan_says_what_the_copied_tables_cost() {
    let mut machine = shop();
    let source = |name: &str, more: &str| {
        let path = format!("code/sources/{name}.toml");
        let engine = "kind = \"database\"\nengine = \"duckdb\"";
        (
            path,
            format!("{engine}\nlocation = \"<gold>/{name}.duckdb\"\n{more}"),
        )
    };
    for (path, text) in [
        source("copied", "mode = \"copy\"\n[tables.a]\nkey = \"id\"\n"),
        source("read", "mode = \"connect\"\n[tables.b]\n"),
        source("empty", ""),
    ] {
        machine.write(&path, &text);
    }
    ask!(machine, plan, PlanRequest, word("intermediate.orders"));
    let plans = files_of(&machine.files, &work("plans"));
    assert_eq!(plans.len(), 1);
    assert_story!(machine, "plan_costs");
}

#[test]
fn mg_req_0682_the_python_a_project_sets_is_the_one_used() {
    let mut machine = shop();
    machine.write("code/models/rated.model.yaml", RATED);
    machine.write(
        "code/models/rated.py",
        "def rated(best):\n    return best\n",
    );
    let rated = || word("intermediate.rated");
    // Ctrl-C while the environment is made ends each command as cancelled.
    machine.cancelled = true;
    ask!(machine, plan, PlanRequest, rated());
    ask!(machine, preview, PreviewRequest, rated());
    ask!(machine, run, RunRequest, rated());
    machine.cancelled = false;
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[python]\ninterpreter = \"tools/python\"\n",
    );
    ask!(machine, ls, LsRequest);
    machine.write("tools/python", "3.13.0 1.0.0");
    ask!(machine, plan, PlanRequest, rated());
    machine.write("tools/python", "3.13.0 2.2.0");
    ask!(machine, plan, PlanRequest, rated());
    assert_story!(machine, "python_set");
}
