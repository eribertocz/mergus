//! MG-REQ-0614, MG-REQ-0676 and MG-REQ-0679: a `.sql` model reads a `.py` one, and a `.py` step
//! reads raw, a seed and a source read in place, with the real binary, the real Python child,
//! `polars` and real DuckDB files. The tests skip when no interpreter with `polars` is found, or when the DuckDB
//! extensions are not cached and cannot be downloaded, and `CI` is unset; in CI they fail
//! instead.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use arrow::array::{Array, ArrayRef};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use arrow::ipc::reader::FileReader;
use arrow::util::display::{ArrayFormatter, FormatOptions};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{EntryKind, FileSystem};
use serde_json::{Value, json};

use crate::new_rows_run::{
    can_publish, gold_model, gold_rows, in_shop, orders_project, shop_source, succeeded,
};
use crate::parameters_run::computed;
use crate::polars_run::polars_python;
use crate::raw_off_run::raw_off_source;
use crate::support::{has_extensions, mergus, new_project, write};

/// Appends `text` to the file at `path`.
#[cfg(test)]
pub(crate) fn append(path: &Path, text: &str) {
    let mut found = RealFileSystem.read(path).unwrap();
    found.extend_from_slice(text.as_bytes());
    RealFileSystem.write(path, &found).unwrap();
}

/// `root` with the interpreter that has `polars`; `None` skips the test.
#[cfg(test)]
fn with_polars(root: PathBuf) -> Option<PathBuf> {
    let interpreter = polars_python(&root)?;
    let python = format!("\n[python]\ninterpreter = '{interpreter}'\n");
    append(&root.join("project.toml"), &python);
    Some(root)
}

/// A new project for the test `name` that runs Polars and has a raw zone; `None` skips it.
#[cfg(test)]
pub(crate) fn project(name: &str) -> Option<PathBuf> {
    with_polars(has_extensions().then(|| new_project(name))?)
}

/// Writes the model `name` of `root`, a file under `models/`.
#[cfg(test)]
pub(crate) fn model(root: &Path, name: &str, text: &str) {
    write(&root.join("models").join(name), text);
}

/// The rows of the result of `model` that the run of `events` in `root` left in work, each value
/// as text, `NULL` for a null, sorted.
#[cfg(test)]
pub(crate) fn rows(root: &Path, events: &[Value], model: &str) -> Vec<Vec<String>> {
    let finished = events
        .iter()
        .find(|event| event["type"] == "step_finished" && event["model"] == model)
        .unwrap_or_else(|| panic!("no step of `{model}`: {events:?}"));
    assert_eq!(finished["status"], "succeeded", "{finished}");
    let candidates = root.join(".mergus").join("work").join("candidates");
    let id = finished["step_id"].as_str().unwrap();
    let bytes = RealFileSystem.read(&candidates.join(id).join("result.arrow"));
    let options = FormatOptions::new().with_null("NULL");
    let mut rows = Vec::new();
    for batch in FileReader::try_new(Cursor::new(bytes.unwrap()), None).unwrap() {
        let batch = batch.unwrap();
        let columns: Vec<ArrayRef> = batch
            .columns()
            .iter()
            .map(|column| match column.data_type() {
                // The instant in UTC: the zone is a name the formatter has no table of.
                DataType::Timestamp(unit, Some(zone)) => {
                    assert_eq!(zone.as_ref(), "UTC");
                    let numbers = cast(column, &DataType::Int64).unwrap();
                    cast(&numbers, &DataType::Timestamp(*unit, None)).unwrap()
                }
                _ => column.clone(),
            })
            .collect();
        let columns: Vec<ArrayFormatter<'_>> = columns
            .iter()
            .map(|column| ArrayFormatter::try_new(column.as_ref(), &options).unwrap())
            .collect();
        for row in 0..batch.num_rows() {
            rows.push(columns.iter().map(|it| it.value(row).to_string()).collect());
        }
    }
    rows.sort();
    rows
}

/// The result `mergus <args> --json` gives in `root`.
#[cfg(test)]
pub(crate) fn result(root: &Path, args: &[&str]) -> Value {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    events.last().unwrap()["result"].clone()
}

/// The error codes `mergus <args> --json` gives in `root`, which it ends with exit code 1.
#[cfg(test)]
pub(crate) fn refused(root: &Path, args: &[&str]) -> Vec<(String, String)> {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let text = |event: &Value, key: &str| event[key].as_str().unwrap().to_owned();
    events
        .iter()
        .filter(|event| event["type"] == "diagnostic" && event["severity"] == "error")
        .map(|event| (text(event, "code"), text(event, "message")))
        .collect()
}

/// A `.py` model whose result has a decimal, a date, a date-time with a time zone, a text and a
/// null in each of them.
const TYPED: &str = r#"import polars as pl


def typed(numbers):
    return numbers.select(
        pl.col("id"),
        pl.when(pl.col("id") < 3).then(pl.col("id").cast(pl.Decimal(12, 2)) / 4).alias("price"),
        pl.when(pl.col("id") < 3).then(pl.date(2026, 3, pl.col("id") + 27)).alias("day"),
        pl.when(pl.col("id") < 3)
        .then(pl.datetime(2026, 3, pl.col("id") + 27, 12, time_zone="Europe/Madrid"))
        .alias("at"),
        pl.when(pl.col("id") < 3).then(pl.lit("ñandú ") + pl.col("id").cast(pl.String)).alias("text"),
    )
"#;

#[test]
fn mg_req_0676_a_gold_sql_model_reads_a_polars_model() {
    let Some(root) = project("sql-reads-polars") else {
        return;
    };
    model(&root, "numbers.sql", "SELECT range + 1 AS id FROM range(3)");
    model(&root, "typed.py", TYPED);
    write(
        &gold_model(&root),
        "SELECT id, price * 2 AS price, price AS same, day + 1 AS day, epoch(CAST(\"at\" AS TIMESTAMP)) AS seconds, \
         \"at\", upper(text) AS text FROM typed WHERE id > 1",
    );
    // Noon in Madrid on 29 March 2026, the first day of its summer time, is 10:00 in UTC.
    let expected = [
        [
            "2",
            "1.00",
            "0.50",
            "2026-03-30",
            "1774778400.0",
            "2026-03-29T10:00:00",
            "ÑANDÚ 2",
        ],
        ["3", "NULL", "NULL", "NULL", "NULL", "NULL", "NULL"],
    ];
    assert_eq!(rows(&root, &succeeded(&root), "orders"), expected);
}

/// A `.py` model of types the raw store holds.
const STORED: &str = r#"import polars as pl


def stored(numbers):
    return numbers.select(
        pl.col("id"),
        (pl.col("id").cast(pl.Decimal(12, 2)) / 4).alias("price"),
        pl.datetime(2026, 3, pl.col("id"), 12, time_zone="UTC").alias("at"),
    )
"#;

#[test]
fn mg_req_0676_a_sql_model_reads_a_polars_result_kept_in_raw() {
    let Some(root) = project("sql-reads-stored") else {
        return;
    };
    model(&root, "numbers.sql", "SELECT range + 1 AS id FROM range(2)");
    model(&root, "stored.py", STORED);
    model(&root, "reads.sql", "SELECT id, price, \"at\" FROM stored");
    model(&root, "mergus.toml", "[stored]\nmaterialize = true\n");
    let expected = [
        ["1", "0.25", "2026-03-01T12:00:00"],
        ["2", "0.50", "2026-03-02T12:00:00"],
    ];
    assert_eq!(rows(&root, &succeeded(&root), "reads"), expected);
    // Without the results in work, the kept one alone is not computed again.
    let work = root.join(".mergus").join("work");
    RealFileSystem
        .remove_dir_all(&work.join("candidates"))
        .unwrap();
    let events = succeeded(&root);
    assert!(
        !computed(&events).contains(&"stored".to_owned()),
        "{events:?}"
    );
    assert_eq!(rows(&root, &events, "reads"), expected);
}

#[test]
fn mg_req_0676_a_polars_type_no_sql_model_reads_is_refused() {
    let Some(root) = project("sql-refuses-polars") else {
        return;
    };
    model(&root, "numbers.sql", "SELECT range + 1 AS id FROM range(3)");
    let nested = "import polars as pl\n\n\ndef nested(numbers):\n    \
                  return numbers.select(pl.concat_list(\"id\", \"id\").alias(\"pair\"))\n";
    model(&root, "nested.py", nested);
    model(&root, "reads.sql", "SELECT pair FROM nested");
    let errors = refused(&root, &["run"]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "MG-0101", "{errors:?}");
    let named = "model `nested`: column `pair` has type ";
    assert!(errors[0].1.starts_with(named), "{errors:?}");
}

/// A `.py` model of two steps: `kept` reads a table of raw, and `all_ids`, the result, reads it,
/// a seed and a table of a source with `raw = false`.
const ALL_IDS: &str = r#"import polars as pl


def kept(shop__orders):
    return shop__orders.filter(pl.col("amount") > 10).select(id="order_id")


def all_ids(kept, seed__codes, erp__sales):
    return pl.concat([kept, seed__codes.select("id"), erp__sales.select(id="sale_id")]).sort("id")
"#;

#[test]
fn mg_req_0614_a_polars_step_reads_raw_a_seed_and_a_source_in_place() {
    let Some(root) = project("polars-reads-raw") else {
        return;
    };
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10), (2, 20), (3, 30)",
        ],
    );
    raw_off_source(&root, "erp", "erp.duckdb", &[40, 50]);
    model(&root, "all_ids.py", ALL_IDS);
    let expected = ["2", "3", "40", "50", "7", "8"].map(|id| vec![id.to_owned()]);
    assert_eq!(rows(&root, &succeeded(&root), "all_ids"), expected);

    // A preview reads raw as the last loads left it, and the source in place as it is.
    in_shop(&root, &["INSERT INTO orders VALUES (4, 40)"]);
    let shown = |step: &str| {
        let shown = result(&root, &["preview", "all_ids", "--step", step]);
        shown["preview"]["untrusted_rows"].clone()
    };
    let ids = |ids: &[i64]| -> Value {
        ids.iter()
            .map(|id| json!([{ "text": id.to_string() }]))
            .collect()
    };
    assert_eq!(shown("all_ids"), ids(&[2, 3, 7, 8, 40, 50]));
    assert_eq!(shown("kept"), ids(&[2, 3]));
}

/// A `.py` model that fails when, while its rows arrive, a file of its child's directory, the only
/// one it writes and shares with Mergus, holds one of them.
const LOOKING: &str = r#"import os

import polars as pl


def looking(shop__orders):
    def look(rows):
        for folder, _, files in os.walk("."):
            for name in files:
                with open(os.path.join(folder, name), "rb") as file:
                    if b"a private " + b"text" in file.read():
                        raise RuntimeError(f"rows of raw in {name}")
        return rows

    return shop__orders.select("note").map_batches(look, streamable=True)
"#;

/// The files under `dir` whose bytes hold `text`.
#[cfg(test)]
fn holding(dir: &Path, text: &[u8]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for path in RealFileSystem.list_dir(dir).unwrap() {
        if RealFileSystem.entry(&path).unwrap().kind == EntryKind::Directory {
            found.extend(holding(&path, text));
        } else if let Ok(bytes) = RealFileSystem.read(&path)
            && bytes.windows(text.len()).any(|window| window == text)
        {
            found.push(path);
        }
    }
    found
}

#[test]
fn mg_req_0679_rows_of_raw_reach_the_child_in_no_file() {
    let Some(root) = project("polars-raw-stream") else {
        return;
    };
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, note VARCHAR, other VARCHAR)",
            "INSERT INTO orders SELECT range, 'a private text ' || range, 'never read' \
             FROM range(200000)",
        ],
    );
    model(&root, "looking.py", LOOKING);
    let events = succeeded(&root);
    assert_eq!(rows(&root, &events, "looking").len(), 200_000);
    // What is left in clear is the result file every model has (MG-REQ-0705), and nothing of
    // the column no plan reads.
    let work = root.join(".mergus");
    let left = holding(&work, b"a private text");
    let names: Vec<_> = left.iter().filter_map(|path| path.file_name()).collect();
    assert_eq!(names, ["result.arrow"], "{left:?}");
    assert!(holding(&work, b"never read").is_empty());
}

/// The published gold table of a `.sql` model that reads a `.py` one that reads raw.
#[test]
fn mg_req_0676_rows_through_a_polars_model_reach_gold() {
    if !can_publish() {
        return;
    }
    let Some(root) = with_polars(orders_project("polars-gold")) else {
        return;
    };
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10), (2, 20)",
        ],
    );
    RealFileSystem
        .remove_file(&root.join("models").join("stg_orders.sql"))
        .unwrap();
    let stg = "import polars as pl\n\n\ndef stg_orders(shop__orders):\n    \
               return shop__orders.select(\"order_id\", pl.col(\"amount\") + 1)\n";
    model(&root, "stg_orders.py", stg);
    succeeded(&root);
    assert_eq!(gold_rows(&root), [(1, 11), (2, 21)]);
    in_shop(&root, &["INSERT INTO orders VALUES (3, 30)"]);
    succeeded(&root);
    assert_eq!(gold_rows(&root), [(1, 11), (2, 21), (3, 31)]);
}
