//! Macros: DuckDB macros only, unique safe names, fingerprint by use.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_ports::{CatalogMacro, MacroRun};
use mergus_project::{LayoutError, Macros, ProjectError, read_macros, sql_calls};
use mergus_sim::{DatabaseFaults, SimDatabase, SimSqlParser};

use super::{ROOT, project};

/// A scalar macro named `name` defined as `definition`.
fn scalar(name: &str, definition: &str) -> CatalogMacro {
    CatalogMacro {
        name: name.to_owned(),
        table: false,
        definition: definition.to_owned(),
    }
}

/// A run that created `macros` and nothing else, with the built-in `sum`.
fn created(macros: Vec<CatalogMacro>) -> MacroRun {
    MacroRun {
        builtins: vec!["sum".to_owned()],
        macros,
        ..MacroRun::default()
    }
}

/// A tree of one statement that calls each function of `calls`.
fn tree(calls: &[&str]) -> String {
    let functions: Vec<String> = calls
        .iter()
        .map(|name| format!(r#"{{"class":"FUNCTION","function_name":"{name}","children":[]}}"#))
        .collect();
    format!(
        r#"{{"error":false,"statements":[{{"node":{{"type":"SELECT_NODE","select_list":[{}]}}}}]}}"#,
        functions.join(",")
    )
}

/// Reads the macros of a project holding `files`, each run as `runs` records it.
fn read(
    files: &[(&str, &str)],
    runs: &[(&str, MacroRun)],
    parser: &SimSqlParser,
) -> Result<Macros, LayoutError> {
    let bytes: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, text)| (*path, text.as_bytes()))
        .collect();
    let fs = project(&bytes)?;
    let database = SimDatabase::new(1, DatabaseFaults::default());
    for (script, run) in runs {
        database.record_macro_run(*script, run.clone());
    }
    read_macros(&fs, Path::new(ROOT), &database, parser)
}

/// The problems of a read that has some.
macro_rules! problems {
    ($read:expr) => {
        match $read {
            Err(LayoutError::Invalid(problems)) => problems,
            other => panic!("expected problems, got {other:?}"),
        }
    };
}

/// A macro file of only one scalar macro.
const GOOD: &str = "CREATE MACRO safe_div(a, b) AS CASE WHEN b = 0 THEN NULL ELSE a / b END;\n";
/// A macro file that also creates a table.
const TABLE: &str = "CREATE MACRO t() AS TABLE SELECT 1;\nCREATE TABLE t (a INTEGER);\n";
/// A macro file with text templating.
const TEMPLATED: &str = "CREATE MACRO m() AS {{ body }};\n";
/// A macro file that changes a setting.
const SET: &str = "SET threads = 1;\n";

/// The runs the real sandboxed session gives for the files of MG-REQ-0641.
fn sandbox_runs() -> [(&'static str, MacroRun); 4] {
    let refusal = |message: &str| MacroRun {
        refused: Some(message.to_owned()),
        ..MacroRun::default()
    };
    let table = MacroRun {
        changed: vec!["duckdb_tables: {'table_name': t}".to_owned()],
        ..MacroRun::default()
    };
    let definition = "CASE WHEN b = 0 THEN NULL ELSE a / b END";
    [
        (GOOD, created(vec![scalar("safe_div", definition)])),
        (TABLE, table),
        (
            TEMPLATED,
            refusal("Parser Error: syntax error at or near \"{\"\n\nLINE 1: CREATE MACRO"),
        ),
        (
            SET,
            refusal("Invalid Input Error: Cannot change configuration option \"threads\""),
        ),
    ]
}

#[test]
fn mg_req_0641_macros_only_create_macro() {
    let (good, table, templated, set) = (GOOD, TABLE, TEMPLATED, SET);
    let parser = SimSqlParser::new();
    parser.record_select_list("CASE WHEN b = 0 THEN NULL ELSE a / b END", tree(&[]));
    let runs = sandbox_runs();
    let only_good = read(&[("code/macros/finance.sql", good)], &runs, &parser).unwrap();
    let names: Vec<&String> = only_good.macros.keys().collect();
    assert_eq!(names, ["safe_div"]);
    assert_eq!(only_good.macros["safe_div"].path, "code/macros/finance.sql");
    let files = [
        ("code/macros/a_table.sql", table),
        ("code/macros/b_templated.sql", templated),
        ("code/macros/c_set.sql", set),
        ("code/macros/finance.sql", good),
        ("code/macros/notes.txt", "not a macro file"),
    ];
    let found = problems!(read(&files, &runs, &parser));
    let shown: Vec<(&str, &str, String)> = found
        .iter()
        .map(|problem| (problem.code(), problem.path(), problem.to_string()))
        .collect();
    assert_eq!(shown.len(), 3, "{shown:#?}");
    assert!(shown.iter().all(|(code, _, _)| *code == "MG-0611"));
    assert_eq!(shown[0].1, "code/macros/a_table.sql");
    assert!(shown[0].2.contains("`duckdb_tables()`"), "{}", shown[0].2);
    assert_eq!(shown[1].1, "code/macros/b_templated.sql");
    assert!(shown[1].2.contains("syntax error"), "{}", shown[1].2);
    assert!(!shown[1].2.contains("LINE 1"), "{}", shown[1].2);
    assert_eq!(shown[2].1, "code/macros/c_set.sql");
}

#[test]
fn mg_req_0642_macro_name_clash_rejected() {
    let first = "CREATE MACRO Safe_Div(a, b) AS a / b;\n";
    let second = "CREATE MACRO safe_div(a, b) AS a / b;\n";
    let builtin = "CREATE MACRO SUM(a) AS a;\n";
    let reserved = "CREATE MACRO As_Of(t) AS t;\n";
    let runs = [
        (first, created(vec![scalar("Safe_Div", "(a / b)")])),
        (second, created(vec![scalar("safe_div", "(a / b)")])),
        (builtin, created(vec![scalar("SUM", "a")])),
        (reserved, created(vec![scalar("As_Of", "t")])),
    ];
    let files = [
        ("code/macros/a.sql", first),
        ("code/macros/b.sql", second),
        ("code/macros/c.sql", builtin),
        ("code/macros/d.sql", reserved),
    ];
    let found = problems!(read(&files, &runs, &SimSqlParser::new()));
    assert_eq!(
        found,
        [
            ProjectError::DuplicateMacro {
                name: "safe_div".to_owned(),
                first: "code/macros/a.sql".to_owned(),
                path: "code/macros/b.sql".to_owned(),
            },
            ProjectError::MacroShadowsBuiltin {
                name: "sum".to_owned(),
                path: "code/macros/c.sql".to_owned(),
                builtin: "sum".to_owned(),
            },
            ProjectError::MacroShadowsBuiltin {
                name: "as_of".to_owned(),
                path: "code/macros/d.sql".to_owned(),
                builtin: "as_of".to_owned(),
            },
        ]
    );
    assert!(found.iter().all(|problem| problem.code() == "MG-0612"));
    assert!(found[0].to_string().contains("`code/macros/a.sql`"));
    assert!(found[0].to_string().contains("`code/macros/b.sql`"));
}

/// The models of MG-REQ-0644: name, text, and the function names of its tree.
const MODELS: [(&str, &str, &[&str]); 3] = [
    (
        "fact_margin",
        "SELECT MARGIN(price, cost) FROM raw.erp__orders",
        &["MARGIN"],
    ),
    (
        "fact_other",
        "SELECT other(price) FROM raw.erp__orders",
        &["other"],
    ),
    (
        "fact_plain",
        "SELECT sum(price) FROM raw.erp__orders",
        &["sum"],
    ),
];

/// A parser that knows the models of [`MODELS`] and the macro bodies of MG-REQ-0644, with
/// `safe_div` defined as `division`.
fn reuse_parser(division: &str) -> SimSqlParser {
    let parser = SimSqlParser::new();
    parser.record_select_list(division, tree(&[]));
    parser.record_select_list("safe_div((p - c), p)", tree(&["safe_div", "-"]));
    parser.record("SELECT * FROM query_table(t)", tree(&["query_table"]));
    parser.record_select_list("(a + 1)", tree(&["+"]));
    for (_, sql, calls) in MODELS {
        parser.record(sql, tree(calls));
    }
    parser
}

/// The definition DuckDB gives for `safe_div`, and the macro file `code/macros/finance.sql` that
/// defines it, with `margin`, which calls it, and the table macro `clean`.
type Finance = (&'static str, &'static str);

/// `code/macros/finance.sql` before its change.
const BEFORE: Finance = (
    "CASE WHEN (b = 0) THEN NULL ELSE (a / b) END",
    "CREATE MACRO safe_div(a, b) AS CASE WHEN b = 0 THEN NULL ELSE a / b END;\n\
     CREATE MACRO margin(p, c) AS safe_div(p - c, p);\n\
     CREATE MACRO clean(t) AS TABLE SELECT * FROM query_table(t);\n",
);

/// `code/macros/finance.sql` after `safe_div` changed.
const AFTER: Finance = (
    "CASE WHEN (b = 0) THEN 0 ELSE (a / b) END",
    "CREATE MACRO safe_div(a, b) AS CASE WHEN b = 0 THEN 0 ELSE a / b END;\n\
     CREATE MACRO margin(p, c) AS safe_div(p - c, p);\n\
     CREATE MACRO clean(t) AS TABLE SELECT * FROM query_table(t);\n",
);

/// The macros of MG-REQ-0644, from `finance` and `code/macros/other.sql`.
fn reuse_macros(
    (division, finance): Finance,
    parser: &SimSqlParser,
) -> Result<Macros, LayoutError> {
    let other = "CREATE MACRO other(a) AS a + 1;\n";
    let table = CatalogMacro {
        name: "clean".to_owned(),
        table: true,
        definition: "SELECT * FROM query_table(t)".to_owned(),
    };
    let created_finance = created(vec![
        table,
        scalar("margin", "safe_div((p - c), p)"),
        scalar("safe_div", division),
    ]);
    let runs = [
        (finance, created_finance),
        (other, created(vec![scalar("other", "(a + 1)")])),
    ];
    let files = [
        ("code/macros/finance.sql", finance),
        ("code/macros/other.sql", other),
    ];
    read(&files, &runs, parser)
}

/// The fingerprint inputs of each model of [`MODELS`], by name, with `finance` as
/// `code/macros/finance.sql`.
fn inputs_with(
    finance: Finance,
) -> Result<BTreeMap<&'static str, BTreeMap<String, String>>, LayoutError> {
    let parser = reuse_parser(finance.0);
    let macros = reuse_macros(finance, &parser)?;
    assert_eq!(
        macros.macros["margin"].calls,
        BTreeSet::from(["safe_div".to_owned()])
    );
    MODELS
        .iter()
        .map(|(name, sql, _)| {
            let calls = sql_calls(&parser, sql)?;
            Ok((*name, macros.fingerprint_inputs(&calls)))
        })
        .collect()
}

#[test]
fn mg_req_0644_macro_change_refingerprints_callers_only() {
    let before = inputs_with(BEFORE).unwrap();
    let after = inputs_with(AFTER).unwrap();
    let keys: Vec<&String> = before["fact_margin"].keys().collect();
    assert_eq!(keys, ["macro:margin", "macro:safe_div"]);
    assert!(before["fact_margin"]["macro:safe_div"].starts_with("sha256:"));
    assert_ne!(before["fact_margin"], after["fact_margin"]);
    assert_eq!(
        before["fact_margin"]["macro:margin"],
        after["fact_margin"]["macro:margin"]
    );
    assert_eq!(before["fact_other"], after["fact_other"]);
    let other: Vec<&String> = before["fact_other"].keys().collect();
    assert_eq!(other, ["macro:other"]);
    assert_eq!(before["fact_plain"], BTreeMap::new());
    assert_eq!(after["fact_plain"], BTreeMap::new());
}

#[test]
fn mg_req_0644_each_overload_parsed_in_its_form() {
    let file = "CREATE MACRO pick(a) AS helper(a), (t) AS TABLE SELECT * FROM query_table(t);\n\
                CREATE MACRO helper(a) AS a;\n";
    let table = CatalogMacro {
        name: "pick".to_owned(),
        table: true,
        definition: "SELECT * FROM query_table(t)".to_owned(),
    };
    let runs = [(
        file,
        created(vec![
            scalar("helper", "a"),
            scalar("pick", "helper(a)"),
            table,
        ]),
    )];
    let parser = SimSqlParser::new();
    parser.record_select_list("a", tree(&[]));
    parser.record_select_list("helper(a)", tree(&["helper"]));
    parser.record("SELECT * FROM query_table(t)", tree(&["query_table"]));
    let macros = read(&[("code/macros/pick.sql", file)], &runs, &parser).unwrap();
    let pick = &macros.macros["pick"];
    assert!(pick.table);
    assert_eq!(pick.overloads.len(), 2);
    assert_eq!(pick.calls, BTreeSet::from(["helper".to_owned()]));
}

#[test]
fn mg_req_0644_1_a_default_value_calls_a_macro() {
    let file = "CREATE MACRO pick(a := helper(1)) AS a;\nCREATE MACRO helper(a) AS a;\n";
    // DuckDB gives the body of `pick` back, not the default value of `a`.
    let macros = vec![scalar("helper", "a"), scalar("pick", "a")];
    let parser = SimSqlParser::new();
    parser.record_select_list("a", tree(&[]));
    let files = [("code/macros/pick.sql", file)];
    let macros = read(&files, &[(file, created(macros))], &parser).unwrap();
    let helper = BTreeSet::from(["helper".to_owned()]);
    assert_eq!(macros.macros["pick"].calls, helper);
    assert_eq!(macros.macros["helper"].calls, BTreeSet::new());
}

#[test]
fn mg_req_0374_the_body_of_a_macro_reads_only_what_a_model_may() {
    let table = |name: &str, definition: &str| CatalogMacro {
        table: true,
        ..scalar(name, definition)
    };
    // The nodes DuckDB gives for a call in `FROM` and for a file read by its name.
    let from = |node: &str| {
        format!(
            r#"{{"error":false,"statements":[{{"node":{{"type":"SELECT_NODE","from_table":{node}}}}}]}}"#
        )
    };
    let call = |name: &str| {
        let function = format!(r#"{{"class":"FUNCTION","function_name":"{name}","children":[]}}"#);
        from(&format!(
            r#"{{"type":"TABLE_FUNCTION","function":{function}}}"#
        ))
    };
    let file = from(r#"{"type":"BASE_TABLE","schema_name":"","table_name":"a.csv"}"#);
    let bodies = [
        ("rows", "FROM read_csv('a.csv')", call("read_csv")),
        ("named", "FROM 'a.csv'", file),
        ("nested", "FROM range_of(1)", call("range_of")),
        ("range_of", "FROM range(1)", call("range")),
    ];
    let parser = SimSqlParser::new();
    parser.record_select_list("getenv('HOME')", tree(&["getenv"]));
    let mut macros = vec![scalar("home", "getenv('HOME')")];
    for (name, body, parsed) in &bodies {
        parser.record(*body, parsed.as_str());
        macros.push(table(name, body));
    }
    let text = "-- What the\nCREATE MACRO Home() AS getenv('HOME'), rows() AS TABLE FROM read_csv('a.csv'), \
                named() AS TABLE FROM 'a.csv';";
    let files = [("code/macros/files.sql", text)];
    let found = problems!(read(&files, &[(text, created(macros))], &parser));
    let places: Vec<_> = found
        .iter()
        .map(|problem| (problem.code(), problem.line()))
        .collect();
    assert_eq!(places, [("MG-0314", Some(2)); 3], "{found:?}");
    let messages: Vec<String> = found.iter().map(ToString::to_string).collect();
    for (message, part) in messages.iter().zip([
        "column 14: function `getenv` in the macro `home`",
        "in the macro `named`",
        "table function `read_csv` in the macro `rows`",
    ]) {
        assert!(message.contains(part), "{part}: {message}");
    }
}
