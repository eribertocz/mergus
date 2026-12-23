//! MG-REQ-0604: a value of every type a run carries is the same everywhere, and a type no run
//! carries is refused by every command, with a change that solves it. With the real binary,
//! DuckLake, Menura and Polars: a test skips without them, unless `CI` is set; then it fails.
// size: the value of each type and the columns of each refused one, in two tables

#![cfg(test)]

use std::path::{Path, PathBuf};

use arrow::array::AsArray;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, FileSystem, SqlText, SqlValue,
    quote_identifier, quote_literal, quote_qualified, sql,
};
use serde_json::Value;

use crate::new_rows_run::can_publish;
use crate::polars_run::polars_python;
use crate::support::{has_extensions, mergus, new_project, run, texts, write};

/// A type as the model writes it.
struct Case {
    /// The name of its model and of its column in the readers.
    name: &'static str,
    /// The DuckDB type of the column.
    data_type: &'static str,
    /// The type the result is held in, when it is another one (MG-REQ-0604.2).
    held: Option<&'static str>,
    /// Its smallest and its largest value, as DuckDB writes them.
    values: [&'static str; 2],
}

const fn case(name: &'static str, data_type: &'static str, values: [&'static str; 2]) -> Case {
    Case {
        name,
        data_type,
        held: None,
        values,
    }
}

const fn as_other(
    name: &'static str,
    data_type: &'static str,
    held: &'static str,
    values: [&'static str; 2],
) -> Case {
    Case {
        held: Some(held),
        ..case(name, data_type, values)
    }
}

const NINES: &str = "99999999999999999999999999999999999999";
const MINUS_NINES: &str = "-99999999999999999999999999999999999999";

/// Every type of MG-REQ-0604.1, then those of MG-REQ-0604.2.
const CASES: [Case; 28] = [
    case("boolean", "BOOLEAN", ["false", "true"]),
    case("tinyint", "TINYINT", ["-128", "127"]),
    case("smallint", "SMALLINT", ["-32768", "32767"]),
    case("integer", "INTEGER", ["-2147483648", "2147483647"]),
    case(
        "bigint",
        "BIGINT",
        ["-9223372036854775808", "9223372036854775807"],
    ),
    case("utinyint", "UTINYINT", ["0", "255"]),
    case("usmallint", "USMALLINT", ["0", "65535"]),
    case("uinteger", "UINTEGER", ["0", "4294967295"]),
    case("ubigint", "UBIGINT", ["0", "18446744073709551615"]),
    case("float", "FLOAT", ["-3.4028235e+38", "3.4028235e+38"]),
    case(
        "double",
        "DOUBLE",
        ["-1.7976931348623157e+308", "1.7976931348623157e+308"],
    ),
    case("small_decimal", "DECIMAL(4,1)", ["-999.9", "999.9"]),
    case("decimal", "DECIMAL(38,0)", [MINUS_NINES, NINES]),
    case(
        "fraction",
        "DECIMAL(38,38)",
        [
            "-.99999999999999999999999999999999999999",
            ".99999999999999999999999999999999999999",
        ],
    ),
    case("varchar", "VARCHAR", ["", "zß水🦆"]),
    case("blob", "BLOB", ["", "\\x00\\xFFa"]),
    case("date", "DATE", ["5877642-06-25 (BC)", "5881580-07-10"]),
    case("time", "TIME", ["00:00:00", "23:59:59.999999"]),
    case(
        "timestamp",
        "TIMESTAMP",
        ["290309-12-22 (BC) 00:00:00", "294247-01-10 04:00:54.775806"],
    ),
    case(
        "timestamp_s",
        "TIMESTAMP_S",
        ["290309-12-22 (BC) 00:00:00", "294247-01-10 04:00:54"],
    ),
    case(
        "timestamp_ms",
        "TIMESTAMP_MS",
        ["290309-12-22 (BC) 00:00:00", "294247-01-10 04:00:54.775"],
    ),
    case(
        "timestamp_ns",
        "TIMESTAMP_NS",
        ["1677-09-22 00:00:00", "2262-04-11 23:47:16.854775806"],
    ),
    case(
        "timestamptz",
        "TIMESTAMP WITH TIME ZONE",
        [
            "290309-12-22 (BC) 00:00:00+00",
            "294247-01-10 04:00:54.775806+00",
        ],
    ),
    case(
        "timestamptz_ns",
        "TIMESTAMPTZ_NS",
        ["1677-09-22 00:00:00+00", "2262-04-11 23:47:16.854775806+00"],
    ),
    as_other("hugeint", "HUGEINT", "DECIMAL(38,0)", [MINUS_NINES, NINES]),
    as_other("uhugeint", "UHUGEINT", "DECIMAL(38,0)", ["0", NINES]),
    as_other(
        "uuid",
        "UUID",
        "VARCHAR",
        [
            "00000000-0000-0000-0000-000000000000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
        ],
    ),
    as_other("json", "JSON", "VARCHAR", ["{\"a\":[1,null]}", "\"z\""]),
];

/// The model of `case`: its smallest value, its largest one and none, by position.
fn case_model(case: &Case) -> SqlText {
    let [smallest, largest] = case.values.map(quote_literal);
    sql!(
        "SELECT position, value::{data_type} AS value FROM (VALUES (1, {smallest}), \
         (2, {largest}), (3, NULL)) AS v (position, value)",
        data_type = SqlText::external(case.data_type),
        smallest,
        largest
    )
}

/// The gold model that reads every case by its position, in SQL.
fn from_sql() -> SqlText {
    let table = |case: &Case| quote_identifier(&format!("t_{}", case.name));
    let columns = CASES.iter().map(|case| {
        let name = quote_identifier(case.name);
        sql!("{table}.value AS {name}", table = table(case), name)
    });
    let joins = CASES
        .iter()
        .map(|case| sql!("JOIN {table} USING (position)", table = table(case)));
    sql!(
        "SELECT position, {columns}\nFROM (SELECT unnest([1, 2, 3]) AS position) AS p\n{joins}",
        columns = SqlText::join(columns, &sql!(", ")),
        joins = SqlText::join(joins, &sql!("\n"))
    )
}

/// [`from_sql`] in Polars.
fn from_py() -> String {
    let inputs: Vec<String> = CASES
        .iter()
        .map(|case| format!("t_{}", case.name))
        .collect();
    let mut body = String::from("import polars as pl\n\n\n");
    body.push_str(&format!("def from_py({}):\n", inputs.join(", ")));
    body.push_str(
        "    found = pl.LazyFrame({\"position\": [1, 2, 3]}, schema={\"position\": pl.Int32})\n",
    );
    for case in &CASES {
        body.push_str(&format!(
            "    found = found.join(t_{0}.rename({{\"value\": \"{0}\"}}), on=\"position\")\n",
            case.name
        ));
    }
    body.push_str("    return found.select(pl.all())\n");
    body
}

/// The file of the gold model `name` of `root`.
fn gold(root: &Path, name: &str) -> PathBuf {
    root.join("models").join("gold").join("t").join(name)
}

/// The rows of the gold table `table` of `root`, as text, by position, and the type of each
/// column.
fn published(root: &Path, table: &str) -> (Vec<String>, Vec<Vec<Option<String>>>) {
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    let lake = root.join("gold");
    let catalog = DuckLakeCatalog {
        alias: "gold".to_owned(),
        metadata: lake.join("catalog.ducklake").display().to_string(),
        data_path: format!("{}/", lake.join("data").display()),
    };
    session.attach_ducklake(&catalog).unwrap();
    let physical = session
        .query_arrow(
            &sql!(
                "SELECT table_name FROM duckdb_tables() WHERE database_name = 'gold' \
                 AND table_name LIKE ? || '%' ORDER BY table_oid DESC"
            ),
            &[SqlValue::Text(format!("gold.t.{table}"))],
        )
        .unwrap();
    let physical = physical[0].column(0).as_string::<i32>().value(0).to_owned();
    let physical = quote_qualified(&["gold", &physical]);
    let types = session
        .describe(&sql!("SELECT * FROM {physical}", physical), &[])
        .unwrap();
    let types = types.into_iter().map(|column| column.data_type).collect();
    let query = sql!(
        "SELECT CAST(COLUMNS(*) AS VARCHAR) FROM {physical} ORDER BY position",
        physical
    );
    let mut rows = Vec::new();
    for batch in session.query_arrow(&query, &[]).unwrap() {
        for row in 0..batch.num_rows() {
            let cells = batch.columns().iter().map(|column| {
                let texts = column.as_string::<i32>();
                column.is_valid(row).then(|| texts.value(row).to_owned())
            });
            rows.push(cells.collect());
        }
    }
    (types, rows)
}

/// The three rows every reader of the cases has.
fn expected() -> Vec<Vec<Option<String>>> {
    let value = |at: usize| {
        let values = CASES.iter().map(move |case| case.values.get(at));
        std::iter::once(Some((at + 1).to_string()))
            .chain(values.map(|value| value.map(|value| (*value).to_owned())))
            .collect()
    };
    vec![value(0), value(1), value(2)]
}

/// The type each column of a reader is held in.
fn held() -> Vec<String> {
    let types = CASES.iter().map(|case| case.held.unwrap_or(case.data_type));
    std::iter::once("INTEGER")
        .chain(types)
        .map(str::to_owned)
        .collect()
}

/// `mergus run` on `root`, which must succeed.
fn runs(root: &Path) {
    let (events, code, stderr) = run(root, &[]);
    assert_eq!(code, Some(0), "{:?}\n{stderr}", errors(&events));
}

/// The columns, with their types, and the rows `mergus preview <model>` shows, by position.
fn preview(root: &Path, model: &str) -> (Vec<String>, Vec<Vec<Option<String>>>) {
    let (events, code, stderr) = mergus(root, &["preview", model, "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let shown = &events.last().unwrap()["result"]["preview"];
    let columns = shown["columns"].as_array().unwrap().iter();
    let types = columns.map(|it| it["type"].as_str().unwrap().to_owned());
    let mut rows = texts(shown);
    rows.sort_by(|one, other| one[0].cmp(&other[0]));
    (types.collect(), rows)
}

/// A new project of one model per case, whose gold models read them all: `from_sql` and, with
/// the interpreter `python`, `from_py`.
fn typed_project(python: Option<&str>) -> PathBuf {
    let root = new_project("types");
    let file = root.join("project.toml");
    let mut project = String::from_utf8(RealFileSystem.read(&file).unwrap()).unwrap();
    let lake = root.join("gold").display().to_string();
    project.push_str(&format!(
        "\n[gold]\nprofile = \"local\"\nlocation = '{lake}'\n"
    ));
    if let Some(python) = python {
        project.push_str(&format!("\n[python]\ninterpreter = '{python}'\n"));
        write(&gold(&root, "from_py.py"), &from_py());
    }
    write(&file, &project);
    for case in &CASES {
        let model = root.join("models").join(format!("t_{}.sql", case.name));
        write(&model, case_model(case).as_str());
    }
    write(&gold(&root, "from_sql.sql"), from_sql().as_str());
    // The tests of a model read the candidate in the types gold stores.
    let nulls = CASES.iter().map(|case| {
        let name = quote_identifier(case.name);
        sql!("(position = 3) = ({name} IS NULL)", name)
    });
    let nulls = SqlText::join(nulls, &sql!(" AND "));
    write(
        &gold(&root, "mergus.toml"),
        &format!("[from_sql.checks]\nexpect = ['{nulls}']\n"),
    );
    write(&root.join("ossie").join("latest"), "t.yaml\n");
    write(&root.join("ossie").join("t.yaml"), OSSIE);
    root
}

/// The Ossie model of the project: one dataset, with the roles Menura asks for.
const OSSIE: &str = r#"version: "0.1.1"
semantic_model:
  - name: t
    custom_extensions:
      - vendor_name: COMMON
        data: '{"namespace": "menura", "version": 1, "security_context": {"roles": ["analyst"], "attributes": []}}'
    datasets:
      - name: from_sql
        source: gold.t.from_sql
        fields:
          - name: position
            expression: {dialects: [{dialect: ANSI_SQL, expression: position}]}
          - name: hugeint
            expression: {dialects: [{dialect: ANSI_SQL, expression: hugeint}]}
          - name: timestamptz_ns
            expression: {dialects: [{dialect: ANSI_SQL, expression: timestamptz_ns}]}
        custom_extensions:
          - vendor_name: COMMON
            data: '{"namespace": "menura", "version": 1, "access": {"mode": "roles", "roles": ["analyst"]}}'
"#;

#[test]
fn mg_req_0604_1_2_a_value_of_every_type_is_the_same_everywhere() {
    let anywhere = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    if !has_extensions() || !can_publish() {
        return;
    }
    let python = polars_python(&anywhere);
    let root = typed_project(python.as_deref());
    runs(&root);
    let (types, rows) = published(&root, "from_sql");
    assert_eq!(types, held());
    assert_eq!(rows, expected());
    if python.is_some() {
        assert_eq!(published(&root, "from_py").1, expected());
        assert_eq!(preview(&root, "from_py").1, expected());
    }
    assert_eq!(preview(&root, "from_sql"), (held(), expected()));
    for case in &CASES {
        let (types, rows) = preview(&root, &format!("t_{}", case.name));
        assert_eq!(types[1], case.held.unwrap_or(case.data_type));
        let values = case.values.map(|value| Some(value.to_owned()));
        let found: Vec<Option<String>> = rows.iter().map(|row| row[1].clone()).collect();
        let [smallest, largest] = values;
        assert_eq!(found, [smallest, largest, None], "{}", case.name);
    }
    // The readers alone run again, on the results kept.
    write(
        &gold(&root, "from_sql.sql"),
        &format!("{} WHERE true", from_sql()),
    );
    if python.is_some() {
        let changed = from_py().replace("pl.all()", "\"position\", pl.exclude(\"position\")");
        write(&gold(&root, "from_py.py"), &changed);
    }
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let computed: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "step_finished")
        .map(|event| &event["model"])
        .collect();
    assert!(
        computed
            .iter()
            .all(|model| model.as_str().unwrap().starts_with("from_")),
        "{computed:?}"
    );
    assert_eq!(published(&root, "from_sql").1, expected());
}

/// The most common query, and the values a run converts from: an `ENUM` and an untyped `NULL`.
#[test]
fn mg_req_0604_2_a_sum_of_integers_runs() {
    if !has_extensions() {
        return;
    }
    let root = new_project("types-sum");
    let model = root.join("models").join("sums.sql");
    write(
        &model,
        "SELECT id % 2 AS k, sum(id) AS n, sum(sum(id)) OVER () AS total, NULL AS none, \
         'b'::ENUM('a', 'b') AS kind FROM raw.seed__codes GROUP BY 1 ORDER BY 1",
    );
    runs(&root);
    let (types, rows) = preview(&root, "sums");
    let decimal = "DECIMAL(38,0)";
    assert_eq!(types, ["BIGINT", decimal, decimal, "INTEGER", "VARCHAR"]);
    let row = |cells: [&str; 3]| {
        let [k, n, total] = cells.map(|cell| Some(cell.to_owned()));
        vec![k, n, total, None, Some("b".to_owned())]
    };
    assert_eq!(rows, [row(["0", "8", "15"]), row(["1", "7", "15"])]);
}

#[test]
fn mg_req_0604_2_a_value_of_more_than_38_digits_fails_the_step() {
    if !has_extensions() {
        return;
    }
    let root = new_project("types-overflow");
    let sql = "SELECT 99999999999999999999999999999999999999::HUGEINT + max(id)::HUGEINT AS n \
               FROM raw.seed__codes";
    write(&root.join("models").join("big.sql"), sql);
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let errors = errors(&events);
    assert_eq!(errors.len(), 1, "{events:?}");
    assert_eq!(errors[0]["code"], "MG-0101");
    let message = errors[0]["message"].as_str().unwrap();
    assert!(
        message.contains("`big`") && message.contains("`n`"),
        "{message}"
    );
    assert!(
        message.contains("100000000000000000000000000000000000007"),
        "{message}"
    );
}

/// The error diagnostics of `events`.
fn errors(events: &[Value]) -> Vec<Value> {
    let is_error = |event: &&Value| event["type"] == "diagnostic" && event["severity"] == "error";
    events.iter().filter(is_error).cloned().collect()
}

/// A value of each kind of type no run carries, with its type and the changes the message must
/// propose, each of which solves it.
const REFUSED: [(&str, &str, &[&str]); 14] = [
    (
        "['a', 'b']",
        "VARCHAR[]",
        &["to_json(tags)", "unnest(tags)"],
    ),
    (
        "[1, 2]::INTEGER[2]",
        "INTEGER[2]",
        &["to_json(tags)", "unnest(tags)"],
    ),
    ("{'a': 1}", "STRUCT(a INTEGER)", &["to_json(tags)"]),
    ("MAP {'k': 1}", "MAP(VARCHAR, INTEGER)", &["to_json(tags)"]),
    (
        "union_value(a := 1)",
        "UNION(a INTEGER)",
        &["to_json(tags)"],
    ),
    ("INTERVAL 1 DAY", "INTERVAL", &["CAST(tags AS VARCHAR)"]),
    ("'101'::BIT", "BIT", &["CAST(tags AS VARCHAR)"]),
    ("'1'::BIGNUM", "BIGNUM", &["CAST(tags AS VARCHAR)"]),
    (
        "'10:00:00+02'::TIMETZ",
        "TIME WITH TIME ZONE",
        &["CAST(tags AS VARCHAR)"],
    ),
    (
        "'10:00:00.000000001'::TIME_NS",
        "TIME_NS",
        &["CAST(tags AS VARCHAR)"],
    ),
    ("1::VARIANT", "VARIANT", &["to_json(tags)"]),
    ("[[1]]", "INTEGER[][]", &["to_json(tags)", "unnest(tags)"]),
    (
        "[{'a': 1}]",
        "STRUCT(a INTEGER)[]",
        &["to_json(tags)", "unnest(tags)"],
    ),
    ("[]", "\"NULL\"[]", &["to_json(tags)", "unnest(tags)"]),
];

/// The one error the command `args` gives in `root`, with exit code 1.
fn refused(root: &Path, args: &[&str]) -> Value {
    let (events, code, stderr) = mergus(root, args);
    assert_eq!(code, Some(1), "{args:?}: {events:?}\n{stderr}");
    let errors = errors(&events);
    assert_eq!(errors.len(), 1, "{args:?}: {events:?}");
    errors[0].clone()
}

#[test]
fn mg_req_0604_3_a_type_no_run_carries_is_refused_with_a_change_that_runs() {
    if !has_extensions() {
        return;
    }
    let root = new_project("types-refused");
    let model = root.join("models").join("tagged.sql");
    for (value, data_type, changes) in REFUSED {
        let first = sql!(
            "WITH found AS (SELECT 1 AS id, {value} AS tags)\nSELECT id, ",
            value = SqlText::external(value)
        );
        write(&model, &format!("{first}tags FROM found"));
        let error = refused(&root, &["validate", "--json"]);
        assert_eq!(error["code"], "MG-0657", "{error}");
        let message = error["message"].as_str().unwrap();
        for part in [
            "`models/tagged.sql`",
            "`tagged`",
            "`tags`",
            &format!("`{data_type}`"),
        ] {
            assert!(message.contains(part), "{part}: {message}");
        }
        for command in ["plan", "run"] {
            let found = refused(&root, &[command, "--json"]);
            assert_eq!(found["message"], error["message"]);
        }
        let found = refused(&root, &["preview", "tagged", "--json"]);
        assert_eq!(found["code"], "MG-0657", "{found}");
        // Exactly what the message proposes, run after run.
        let proposed: Vec<&str> = message
            .split('`')
            .filter(|part| part.ends_with(" AS tags"))
            .collect();
        assert_eq!(proposed.len(), changes.len(), "{message}");
        for (proposed, change) in proposed.iter().zip(changes) {
            assert_eq!(*proposed, format!("{change} AS tags"));
            write(&model, &format!("{first}{proposed} FROM found"));
            let (events, code, stderr) = mergus(&root, &["validate", "--json"]);
            if data_type.ends_with("[][]") || data_type.ends_with(")[]") {
                // One level less, whose own error proposes the next change.
                assert!(code == Some(0) || *change == "unnest(tags)", "{events:?}");
                continue;
            }
            assert_eq!(code, Some(0), "{proposed}: {events:?}\n{stderr}");
            runs(&root);
        }
    }
}

/// A list between two steps of one model, and every refused column of a result, each once.
#[test]
fn mg_req_0604_3_any_type_is_allowed_between_two_steps() {
    if !has_extensions() {
        return;
    }
    let root = new_project("types-steps");
    let model = root.join("models").join("counted.sql");
    let steps = "WITH lists AS (SELECT list(id) AS ids, map([1], [2]) AS m FROM raw.seed__codes)\n";
    write(&model, &format!("{steps}SELECT len(ids) AS n FROM lists"));
    runs(&root);
    assert_eq!(preview(&root, "counted").1, [[Some("2".to_owned())]]);

    // Raw is loaded now, so every command knows the columns of the seed.
    write(
        &model,
        &format!("{steps}SELECT ids, 1 AS one, m AS \"My map\" FROM lists"),
    );
    for command in ["validate", "plan", "run"] {
        let (events, code, stderr) = mergus(&root, &[command, "--json"]);
        assert_eq!(code, Some(1), "{command}: {events:?}\n{stderr}");
        let errors = errors(&events);
        assert_eq!(errors.len(), 2, "{command}: {events:?}");
        let message = |at: usize| errors[at]["message"].as_str().unwrap().to_owned();
        assert!(message(0).contains("`BIGINT[]`"), "{}", message(0));
        assert!(
            message(1).contains("`to_json(\"My map\") AS \"My map\"`"),
            "{}",
            message(1)
        );
    }
}

/// The columns of a raw table are known from its last load, and before any load the type of
/// a model that reads it is not.
#[test]
fn mg_req_0604_3_the_last_load_gives_the_types_of_raw() {
    if !has_extensions() {
        return;
    }
    let root = new_project("types-raw");
    let database = RealDatabase::new(&root.join("cache"));
    let location = DatabaseLocation::File(root.join("erp.duckdb"));
    let mut erp = database.connect(&location).unwrap();
    let table = sql!("CREATE TABLE orders AS SELECT 1::BIGINT AS id, 2::BIGINT AS amount");
    erp.execute(&table, &[]).unwrap();
    drop(erp);
    let source = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\n\
                  [tables.orders]\nkey = \"id\"\n";
    write(&root.join("sources").join("erp.toml"), source);
    let model = root.join("models").join("amounts.sql");
    let list = "SELECT list(amount) AS amounts FROM raw.erp__orders";
    write(&model, list);
    let (events, code, stderr) = mergus(&root, &["validate", "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    write(&model, "SELECT sum(amount) AS amounts FROM raw.erp__orders");
    runs(&root);
    write(&model, list);
    for command in ["validate", "plan"] {
        let error = refused(&root, &[command, "--json"]);
        assert_eq!(error["code"], "MG-0657", "{command}: {error}");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("`BIGINT[]`"), "{command}: {message}");
    }
}
