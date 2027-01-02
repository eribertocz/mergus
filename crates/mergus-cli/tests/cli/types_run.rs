//! MG-REQ-0604.4: a value of every type of Pauta is the same everywhere, and a column of another
//! type is refused by every command, with the cast that solves it. With the real binary,
//! DuckLake, Menura and Polars: a test skips without them, unless `CI` is set; then it fails.
// size: the value of each type and the columns of each refused one, in two tables

#![cfg(test)]

use std::path::{Path, PathBuf};

use arrow::array::AsArray;
use mergus_ports::{SqlText, SqlValue, quote_identifier, quote_literal, quote_qualified, sql};
use mergus_sim::WrittenModel;
use serde_json::Value;

use crate::new_rows_run::can_publish;
use crate::polars_inputs_run::append;
use crate::polars_run::polars_python;
use crate::support::{declare, has_extensions, mergus, new_project, run, store_of, texts, write};

/// A type as the model declares it.
struct Case {
    /// The name of its model and of its column in the readers.
    name: &'static str,
    /// The type of Pauta.
    pauta: &'static str,
    /// The type DuckDB gives it.
    data_type: &'static str,
    /// Its smallest and its largest value, as DuckDB writes them.
    values: [&'static str; 2],
}

const fn case(
    name: &'static str,
    pauta: &'static str,
    data_type: &'static str,
    values: [&'static str; 2],
) -> Case {
    Case {
        name,
        pauta,
        data_type,
        values,
    }
}

const NINES: &str = "99999999999999999999999999999999999999";
const MINUS_NINES: &str = "-99999999999999999999999999999999999999";

/// Every type of Pauta.
const CASES: [Case; 21] = [
    case("boolean", "boolean", "BOOLEAN", ["false", "true"]),
    case("tiny", "int8", "TINYINT", ["-128", "127"]),
    case("small", "int16", "SMALLINT", ["-32768", "32767"]),
    case("whole", "int32", "INTEGER", ["-2147483648", "2147483647"]),
    case(
        "big",
        "int64",
        "BIGINT",
        ["-9223372036854775808", "9223372036854775807"],
    ),
    case(
        "single",
        "float32",
        "FLOAT",
        ["-3.4028235e+38", "3.4028235e+38"],
    ),
    case(
        "double",
        "float64",
        "DOUBLE",
        ["-1.7976931348623157e+308", "1.7976931348623157e+308"],
    ),
    case(
        "small_decimal",
        "decimal(4,1)",
        "DECIMAL(4,1)",
        ["-999.9", "999.9"],
    ),
    case(
        "big_decimal",
        "decimal(38,0)",
        "DECIMAL(38,0)",
        [MINUS_NINES, NINES],
    ),
    case(
        "fraction",
        "decimal(38,38)",
        "DECIMAL(38,38)",
        [
            "-.99999999999999999999999999999999999999",
            ".99999999999999999999999999999999999999",
        ],
    ),
    case("text", "string", "VARCHAR", ["", "zß水🦆"]),
    case("bytes", "binary", "BLOB", ["", "\\x00\\xFFa"]),
    case(
        "day",
        "date",
        "DATE",
        ["5877642-06-25 (BC)", "5881580-07-10"],
    ),
    case("hour", "time", "TIME", ["00:00:00", "23:59:59.999999"]),
    case(
        "moment",
        "timestamp",
        "TIMESTAMP",
        ["290309-12-22 (BC) 00:00:00", "294247-01-10 04:00:54.775806"],
    ),
    case(
        "instant",
        "timestamptz",
        "TIMESTAMP WITH TIME ZONE",
        [
            "290309-12-22 (BC) 00:00:00+00",
            "294247-01-10 04:00:54.775806+00",
        ],
    ),
    case(
        "identifier",
        "uuid",
        "UUID",
        [
            "00000000-0000-0000-0000-000000000000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
        ],
    ),
    case("document", "json", "JSON", ["{\"a\":[1,null]}", "\"z\""]),
    case("list", "{list: int32}", "INTEGER[]", ["[]", "[1, 2]"]),
    case(
        "parts",
        "{struct: {id: int32, name: string}}",
        "STRUCT(id INTEGER, \"name\" VARCHAR)",
        ["{'id': 1, 'name': a}", "{'id': 2, 'name': b}"],
    ),
    case(
        "pairs",
        "{map: {key: string, value: int32}}",
        "MAP(VARCHAR, INTEGER)",
        ["{a=1}", "{b=2}"],
    ),
];

/// The model of `case`: its smallest value, its largest one and none, by position.
fn case_model(case: &Case) -> WrittenModel {
    let [smallest, largest] = case.values.map(quote_literal);
    let sql = sql!(
        "SELECT position, value::{data_type} AS value FROM (VALUES (1, {smallest}), \
         (2, {largest}), (3, NULL)) AS v (position, value)",
        data_type = SqlText::external(case.data_type),
        smallest,
        largest
    );
    let columns = ["position: int32", &format!("value: {}", case.pauta)];
    let name = format!("intermediate.t_{}", case.name);
    WrittenModel::sql(&name, &[], &columns, sql.as_str())
}

/// The tables that both readers of the cases read, and the columns they give.
fn read() -> (Vec<String>, Vec<String>) {
    let inputs = CASES.iter().map(|it| format!("intermediate.t_{}", it.name));
    let columns = CASES.iter().map(|it| format!("{}: {}", it.name, it.pauta));
    let columns = std::iter::once("position: int32".to_owned()).chain(columns);
    (inputs.collect(), columns.collect())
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

/// The rows of the gold table `table` of `root`, as text, by position, and the type of each
/// column.
fn published(root: &Path, table: &str) -> (Vec<String>, Vec<Vec<Option<String>>>) {
    let (mut session, store) = store_of(root);
    let physical = session
        .query_arrow(
            &sql!(
                "SELECT table_name FROM duckdb_tables() WHERE database_name = ? \
                 AND schema_name = 'gold' AND table_name LIKE ? || '%' ORDER BY table_oid DESC"
            ),
            &[
                SqlValue::Text(store.clone()),
                SqlValue::Text(format!("t.{table}")),
            ],
        )
        .unwrap();
    let physical = physical[0].column(0).as_string::<i32>().value(0).to_owned();
    let physical = quote_qualified(&[&store, "gold", &physical]);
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
    let types = CASES.iter().map(|case| case.data_type);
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
    let (inputs, columns) = read();
    let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
    let columns: Vec<&str> = columns.iter().map(String::as_str).collect();
    if let Some(python) = python {
        let file = root.join("code/project.toml");
        append(&file, &format!("\n[python]\ninterpreter = '{python}'\n"));
        let code = from_py();
        // Polars has neither of these: it gives their text.
        let text = columns.iter().map(|column| match *column {
            "identifier: uuid" => "identifier: string",
            "document: json" => "document: string",
            other => other,
        });
        let columns: Vec<&str> = text.collect();
        let reader = ("from_py", code.as_str());
        let reader = WrittenModel::python("gold.t.from_py", &inputs, &columns, reader);
        declare(&root, &[reader]);
    }
    let models: Vec<WrittenModel> = CASES.iter().map(case_model).collect();
    declare(&root, &models);
    let reader = WrittenModel::sql("gold.t.from_sql", &inputs, &columns, from_sql().as_str());
    declare(&root, &[reader]);
    write(&root.join("code/ossie").join("latest"), "t.yaml\n");
    write(&root.join("code/ossie").join("t.yaml"), OSSIE);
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
          - name: big_decimal
            expression: {dialects: [{dialect: ANSI_SQL, expression: big_decimal}]}
          - name: instant
            expression: {dialects: [{dialect: ANSI_SQL, expression: instant}]}
        custom_extensions:
          - vendor_name: COMMON
            data: '{"namespace": "menura", "version": 1, "access": {"mode": "roles", "roles": ["analyst"]}}'
"#;

#[test]
fn mg_req_0604_4_a_value_of_every_type_is_the_same_everywhere() {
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
        assert_eq!(preview(&root, "gold.t.from_py").1, expected());
    }
    assert_eq!(preview(&root, "gold.t.from_sql"), (held(), expected()));
    for case in &CASES {
        let (types, rows) = preview(&root, &format!("intermediate.t_{}", case.name));
        assert_eq!(types[1], case.data_type);
        let values = case.values.map(|value| Some(value.to_owned()));
        let found: Vec<Option<String>> = rows.iter().map(|row| row[1].clone()).collect();
        let [smallest, largest] = values;
        assert_eq!(found, [smallest, largest, None], "{}", case.name);
    }
    // The readers alone run again, on the results kept.
    let models = root.join("code/models");
    let changed = format!("{} WHERE true", from_sql());
    write(&models.join("from_sql.sql"), &changed);
    if python.is_some() {
        let changed = from_py().replace("pl.all()", "\"position\", pl.exclude(\"position\")");
        write(&models.join("from_py.py"), &changed);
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
            .all(|model| model.as_str().unwrap().starts_with("gold.t.from_")),
        "{computed:?}"
    );
    assert_eq!(published(&root, "from_sql").1, expected());
}

/// The error diagnostics of `events`.
fn errors(events: &[Value]) -> Vec<Value> {
    let is_error = |event: &&Value| event["type"] == "diagnostic" && event["severity"] == "error";
    events.iter().filter(is_error).cloned().collect()
}

/// A value of each kind of type that Pauta has not, or that does not fit in the declared one,
/// with the declared type and the cast the message must propose, which solves it.
const REFUSED: [(&str, &str, &str); 12] = [
    ("sum(id)", "int64", "BIGINT"),
    ("sum(id)", "decimal(38,0)", "DECIMAL(38,0)"),
    ("any_value('b'::ENUM('a', 'b'))", "string", "VARCHAR"),
    ("any_value(INTERVAL 1 DAY)", "string", "VARCHAR"),
    ("any_value('101'::BIT)", "string", "VARCHAR"),
    ("any_value('10:00:00+02'::TIMETZ)", "string", "VARCHAR"),
    (
        "any_value('2026-01-01'::TIMESTAMP_NS)",
        "timestamp",
        "TIMESTAMP",
    ),
    (
        "any_value([1, 2]::INTEGER[2])",
        "{list: int32}",
        "INTEGER[]",
    ),
    ("list(id)", "{list: int32}", "INTEGER[]"),
    ("any_value('1')", "int32", "INTEGER"),
    ("any_value(1::BIGINT)", "int32", "INTEGER"),
    (
        "any_value(1.55::DECIMAL(3,2))",
        "decimal(4,1)",
        "DECIMAL(4,1)",
    ),
];

/// A project whose one model `tagged` gives `value` as `tags`, declared of the type `pauta`.
fn tag(root: &Path, value: &str, pauta: &str) {
    let columns = ["\"n\": int64", &format!("tags: {pauta}")];
    let value = SqlText::external(value);
    let sql = sql!(
        "SELECT count(*) AS n, {value} AS tags FROM seed__codes",
        value
    );
    let seed = "raw.seed__codes";
    let tagged = WrittenModel::sql("intermediate.tagged", &[seed], &columns, sql.as_str());
    declare(
        root,
        &[WrittenModel::external(seed, &["id: int64"]), tagged],
    );
}

#[test]
fn mg_req_0604_4_another_type_is_refused_with_a_cast_that_runs() {
    if !has_extensions() {
        return;
    }
    let root = new_project("types-refused");
    for (value, pauta, duckdb) in REFUSED {
        tag(&root, value, pauta);
        let cast = format!("CAST(tags AS {duckdb})");
        for command in [
            &["validate", "--json"][..],
            &["plan", "--json"],
            &["run", "--json"],
            &["preview", "intermediate.tagged", "--json"],
        ] {
            let (events, code, stderr) = mergus(&root, command);
            assert_eq!(code, Some(1), "{value} {command:?}: {events:?}\n{stderr}");
            let errors = errors(&events);
            assert_eq!(errors.len(), 1, "{value} {command:?}: {events:?}");
            assert_eq!(errors[0]["code"], "MG-0661", "{events:?}");
            assert_eq!(errors[0]["rule"], "T205", "{events:?}");
            let message = errors[0]["message"].as_str().unwrap();
            assert!(message.starts_with("`code/models/tagged.sql`"), "{message}");
            assert!(message.contains(&cast), "{cast}: {message}");
        }
        // Exactly what the message proposes, over the value.
        tag(&root, &cast.replace("tags", value), pauta);
        // Each one is another type of the same column (MG-REQ-0668).
        let (events, code, stderr) = run(&root, &["--accept", "intermediate.tagged"]);
        assert_eq!(code, Some(0), "{:?}\n{stderr}", errors(&events));
    }
}

/// Any type is allowed inside of a model.
#[test]
fn mg_req_0604_4_any_type_is_allowed_inside_of_a_model() {
    if !has_extensions() {
        return;
    }
    let root = new_project("types-steps");
    let seed = "raw.seed__codes";
    let sql = "WITH lists AS (SELECT list(id) AS ids, INTERVAL 1 DAY AS day FROM seed__codes)\n\
               SELECT len(ids) AS total, CAST(epoch(day) AS BIGINT) AS seconds FROM lists";
    let columns = ["total: int64", "seconds: int64"];
    let counted = WrittenModel::sql("intermediate.counted", &[seed], &columns, sql);
    declare(
        &root,
        &[WrittenModel::external(seed, &["id: int64"]), counted],
    );
    runs(&root);
    let row = ["2", "86400"].map(|cell| Some(cell.to_owned()));
    assert_eq!(preview(&root, "intermediate.counted").1, [row]);
}
