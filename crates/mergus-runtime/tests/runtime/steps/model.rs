//! What the steps of a model are and what each may read.

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{
    PythonFunction, PythonParameter, PythonParameterKind, PythonReturn, PythonReturned,
    ResultColumn, SqlText, sql,
};
use mergus_project::{
    KnownTables, LayoutError, ModelLanguage, PythonLib, WrittenStep, read_configuration,
    read_layout, read_model_reads, read_python_model, read_python_steps, read_sql_step,
    read_sql_steps, sql_schema,
};
use mergus_sim::SimPython;
use serde_json::json;

use super::{PATH, ROOT, assert_error, found, project};

/// The name, the title and the text of each step.
fn shown(steps: &[WrittenStep]) -> Vec<(&str, Option<&str>, &str)> {
    steps
        .iter()
        .map(|step| {
            (
                step.name.as_str(),
                step.title.as_deref(),
                step.text.as_str(),
            )
        })
        .collect()
}

/// The function `name` of a `.py` file, its `def` at `line`, that returns SQL.
fn function(name: &str, parameter: Option<&str>, line: u32) -> PythonFunction {
    let parameters = parameter.map(|name| PythonParameter {
        name: name.to_owned(),
        kind: PythonParameterKind::Positional,
        line,
        column: 5,
        annotation: None,
    });
    PythonFunction {
        name: name.to_owned(),
        is_async: false,
        parameters: parameters.into_iter().collect(),
        returns: vec![PythonReturn {
            value: PythonReturned::String {
                value: "SELECT 1".to_owned(),
            },
            line: line + 1,
            column: 5,
        }],
        line,
        column: 1,
    }
}

/// A Python port that reads `text` as a file with `functions`.
fn python(text: &str, functions: Vec<PythonFunction>) -> SimPython {
    let python = SimPython::new();
    python.record(
        text,
        json!({ "version": 1, "functions": functions, "imports": [], "calls": [] }).to_string(),
    );
    python
}

/// A query whose list of steps is recursive.
const RECURSIVE: SqlText = sql!(
    "WITH RECURSIVE t AS (SELECT 1 AS n UNION ALL SELECT n + 1 FROM t \
         WHERE n < 3) SELECT * FROM t"
);

#[test]
fn mg_req_0671_model_is_ordered_steps() {
    // MG-REQ-0671.1 and .5: each top-level CTE is a step, the final query the last one.
    let text = "-- What was sold\n--\n-- by store\nWITH sales AS (\n    \
                SELECT * FROM erp__sales -- kept\n),\n/* Only\n   the open */\nopen AS (\n    \
                WITH inner_one AS (SELECT * FROM sales)\n    SELECT * FROM inner_one\n)\n\
                -- The result\nSELECT * FROM open\n";
    let steps = read_sql_steps(PATH, text).unwrap();
    assert_eq!(
        shown(&steps),
        [
            (
                "sales",
                Some("What was sold\n\nby store"),
                "SELECT * FROM erp__sales -- kept"
            ),
            (
                "open",
                Some("Only\n  the open"),
                "WITH inner_one AS (SELECT * FROM sales)\nSELECT * FROM inner_one"
            ),
            ("_step3", Some("The result"), "SELECT * FROM open"),
        ]
    );
    assert!(steps.iter().all(|step| step.language.engine() == "duckdb"));
    assert_eq!(found(text), []);
    // Without a top-level `WITH`, one step.
    let one = read_sql_steps(PATH, "SELECT * FROM (WITH a AS (SELECT 1 AS x) FROM a)").unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].name, "_step1");

    // MG-REQ-0671.3: a recursive list of steps is an error; inside a step it is not.
    assert_error(
        RECURSIVE.as_str(),
        "MG-0631",
        1,
        "write the recursive expression inside a step",
    );
    let inside = sql!("SELECT * FROM ({text})", text = RECURSIVE);
    assert_eq!(found(inside.as_str()), []);
    // MG-REQ-0671.4: at least one step.
    for text in ["", "-- nothing\n", ";\n"] {
        let found = found(text);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert_eq!(found[0].0, "MG-0632");
        assert!(found[0].2.contains("a model needs at least one step"));
    }
}

#[test]
fn mg_req_0671_2_python_steps_are_public_functions() {
    let path = "models/marts/fact_sales.py";
    let text = "import os\n\n# The result\ndef fact_sales(totals):\n    return \"SELECT 1\"\n\n\
                # not a title\n\n@cached(\n    size=1,\n)\ndef totals():\n    return \"\"\"\n\
                SELECT 1\n\"\"\"\n\n# The helper\ndef _helper():\n    pass\n";
    let read = python(
        text,
        vec![
            function("fact_sales", Some("totals"), 4),
            function("totals", None, 12),
            function("_helper", None, 18),
        ],
    );
    let steps = read_python_steps(path, text.as_bytes(), &read).unwrap();
    assert_eq!(
        shown(&steps),
        [
            (
                "totals",
                None,
                "@cached(\n    size=1,\n)\ndef totals():\n    return \"\"\"\nSELECT 1\n\"\"\""
            ),
            (
                "fact_sales",
                Some("The result"),
                "def fact_sales(totals):\n    return \"SELECT 1\""
            ),
        ]
    );
    assert!(
        steps
            .iter()
            .all(|step| step.language == ModelLanguage::Python)
    );
    assert_eq!(steps[0].language.engine(), "polars");
    // MG-REQ-0671.4: no public function is no step.
    let text = "def _helper():\n    pass\n";
    let read = read_python_model(
        path,
        text.as_bytes(),
        &KnownTables::default(),
        &PythonLib::default(),
        &python(text, vec![function("_helper", None, 1)]),
    );
    let Err(LayoutError::Invalid(problems)) = read else {
        panic!("{read:?}");
    };
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].code(), "MG-0632");
}

#[test]
fn mg_req_0672_step_names_checked() {
    let model = |first: &str, second: &str| {
        "WITH first AS (\n    SELECT 1 AS id\n),\nsecond AS (\n    SELECT * FROM first\n\
         )\nSELECT * FROM second\n"
            .replace("first", first)
            .replace("second", second)
    };
    // The names Mergus gives and the names a user gives are valid, the last one unwritten.
    for (first, second) in [("_step1", "_step2"), ("sales", "_step2"), ("a", "b_2")] {
        assert_eq!(found(&model(first, second)), [], "{first} {second}");
    }
    // MG-REQ-0672.3: the name of another position.
    assert_error(&model("_step1", "_step3"), "MG-0633", 4, "name it `_step2`");
    assert_error(&model("_step2", "b"), "MG-0633", 1, "name it `_step1`");
    // MG-REQ-0672.1: the pattern, the reserved start and the names of the project.
    assert_error(&model("Sales", "b"), "MG-0634", 1, "name it `sales`");
    assert_error(&model("a", "\"b c\""), "MG-0634", 4, "name it `b_c`");
    assert_error(&model("_stepper", "b"), "MG-0634", 1, "name it `stepper`");
    for taken in ["stg_orders", "erp__sales", "seed__countries", "fact_sales"] {
        assert_error(&model("a", taken), "MG-0634", 4, "name it `_step2`");
    }
    // A name used twice, whatever its case; DuckDB says it without a place.
    let twice = "WITH a AS (SELECT 1 AS id),\nA AS (SELECT * FROM a)\nSELECT * FROM a";
    assert_error(twice, "MG-0635", 2, "name it `_step2`");
}

/// A model whose first step is `text`.
fn step(text: &str) -> String {
    "WITH a AS (\n    text\n)\nSELECT * FROM a\n".replace("text", text)
}

#[test]
fn mg_req_0674_duckdb_step_is_one_checked_query() {
    assert_eq!(found(&step("SELECT * FROM stg_orders")), []);
    // Exactly one query, with the checks of MG-REQ-0307 and MG-REQ-0374 in each step.
    for text in ["SELECT 1; SELECT 2", "INSERT INTO x VALUES (1)", ""] {
        let found = found(&step(text));
        assert!(
            found.iter().any(|(code, _, _)| *code == "MG-0314"),
            "{text}: {found:?}"
        );
    }
    assert_error(
        &step("SELECT * FROM read_csv('x.csv')"),
        "MG-0314",
        2,
        "read_csv",
    );
    assert_error(&step("SELECT getenv('HOME')"), "MG-0314", 2, "getenv");
    assert_error(
        &step("SELECT * FROM stg_order"),
        "MG-0313",
        2,
        "`stg_orders`",
    );
    // Two statements at the top are not one model.
    assert_eq!(found("SELECT 1; SELECT 2")[0].0, "MG-0314");
}

#[test]
fn mg_req_0674_parameters_bound_and_schema_prepared() {
    // The parameters of every step are bound, and the schema is that of the prepared query.
    let text = step("SELECT $run_date AS day, amount FROM erp__sales WHERE sold_at < $period_end");
    let (files, root) = (project(&text), Path::new(ROOT));
    let layout = read_layout(&files, root).unwrap();
    let known = KnownTables::new(&layout, &read_configuration(&files, root).unwrap());
    let read = read_sql_step(PATH, text.as_bytes(), &known, &RealSqlParser::new()).unwrap();
    assert_eq!(read.parameters, ["run_date", "period_end"]);
    assert_eq!(read.text, text);
    assert_eq!(
        read.sql.as_str(),
        step(
            "SELECT $run_date AS day, amount FROM raw.erp__sales WHERE sold_at < \
             CAST($period_end AS TIMESTAMPTZ)"
        )
    );
    let database = RealDatabase::caching_in(Path::new("/nonexistent"));
    let column = |name: &str, data_type: &str| ResultColumn {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
    };
    let sales = vec![column("amount", "BIGINT"), column("sold_at", "TIMESTAMP")];
    let inputs = BTreeMap::from([("raw.erp__sales".to_owned(), sales)]);
    assert_eq!(
        sql_schema(&database, &read, &inputs).unwrap(),
        [column("day", "DATE"), column("amount", "BIGINT")]
    );
}

/// A model that reads earlier steps, models, raw tables and seeds, with or without the schema.
const READS: &str = "WITH sales AS (\n    SELECT * FROM erp__sales JOIN raw.erp__stores USING (id)\n),\n\
                totals AS (\n    SELECT * FROM sales JOIN seed__countries USING (id)\n)\n\
                SELECT * FROM totals JOIN sales USING (id) JOIN stg_orders USING (id)\n";

#[test]
fn mg_req_0676_steps_chain_and_resolve() {
    assert_eq!(found(READS), []);
    // MG-REQ-0676.2: the first step may read nothing.
    for first in ["SELECT 1 AS id", "SELECT * FROM range(3)", "VALUES (1)"] {
        assert_eq!(found(&step(first)), []);
    }
    // MG-REQ-0676.3: a step that skips the one before it, at its name; the last one at its
    // first word. A CTE inside the step hides the step of the same name.
    let skips = "WITH a AS (SELECT 1 AS id),\nb AS (SELECT * FROM stg_orders),\n\
                 c AS (SELECT * FROM a, b)\n\nSELECT * FROM b";
    let found_in = found(skips);
    assert_eq!(found_in.len(), 2, "{found_in:?}");
    assert_eq!((found_in[0].0, found_in[0].1), ("MG-0636", Some(2)));
    assert!(
        found_in[0].2.contains("step `b` does not read `a`"),
        "{found_in:?}"
    );
    assert_eq!((found_in[1].0, found_in[1].1), ("MG-0636", Some(5)));
    assert!(
        found_in[1].2.contains("step `_step4` does not read `c`"),
        "{found_in:?}"
    );
    let hidden = "WITH a AS (SELECT 1 AS id)\nFROM (WITH a AS (SELECT 2 AS id) FROM a)";
    assert_error(hidden, "MG-0636", 2, "`a`, the step before it");
    // A step that names itself or a later one.
    let itself = "WITH a AS (SELECT 1 AS id),\nb AS (\n    SELECT * FROM a\n    JOIN b USING (id)\n\
                  )\nSELECT * FROM b";
    assert_error(
        itself,
        "MG-0638",
        4,
        "step `b` reads `b`, which is the step itself",
    );
    let later = "WITH a AS (\n    SELECT * FROM b\n),\nb AS (SELECT * FROM a)\nSELECT * FROM b";
    assert_error(
        later,
        "MG-0638",
        2,
        "step `a` reads `b`, which is a later step",
    );
    assert_error("SELECT * FROM _step1", "MG-0638", 1, "the step itself");
}

#[test]
fn mg_req_0676_4_closest_known_name_suggested() {
    // Within 3 edits, ties by name order.
    let last =
        |name: &str| "WITH total AS (SELECT 1 AS id)\nSELECT * FROM total, ".to_owned() + name;
    for (name, closest) in [
        ("totals", Some("total")),
        ("erp_sales", Some("erp__sales")),
        ("raw.erp_store", Some("raw.erp__stores")),
        ("dim_sture", Some("dim_store")),
        ("quarterly_report", None),
    ] {
        let found = found(&last(name));
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert_eq!((found[0].0, found[0].1), ("MG-0313", Some(2)), "{name}");
        match closest {
            Some(closest) => assert!(
                found[0].2.contains(&format!("did you mean `{closest}`?")),
                "{found:?}"
            ),
            None => assert!(!found[0].2.contains("did you mean"), "{found:?}"),
        }
    }
}

#[test]
fn mg_req_0676_5_references_of_every_step() {
    // The references are the models, with the raw tables, that the steps name.
    let (files, root) = (project(READS), Path::new(ROOT));
    let layout = read_layout(&files, root).unwrap();
    let known = KnownTables::new(&layout, &read_configuration(&files, root).unwrap());
    let parser = RealSqlParser::new();
    let reads = read_model_reads(&files, root, &layout, &known, &parser, &[]).unwrap();
    assert_eq!(
        reads["fact_sales"].tables,
        [
            "raw.erp__sales",
            "raw.erp__stores",
            "raw.seed__countries",
            "stg_orders"
        ]
    );
}
