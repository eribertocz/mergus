//! MG-REQ-0452: `mergus run`, the real binary on real files, loads the file sources of the
//! project into raw before its models read them, and reports the lines of their loads; an
//! Excel file too, with the sheets that no table reads (MG-REQ-0462.5). A
//! DuckDB source cannot hold two columns equal but for letter case, so MG-REQ-0408 is tested
//! on the inputs of a run, in `mergus-cycle`, from a simulated source. The test skips when
//! the DuckDB extensions the run loads are not cached and cannot be downloaded and `CI` is
//! unset; in CI it fails instead.

use std::path::{Path, PathBuf};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, quote_identifier, sql};
use serde_json::Value;

use crate::state::mergus;
use crate::support;
use mergus_sim::WrittenModel;

use support::{declare, has_extensions, new_project, run, write};

/// The rows the step of `model` wrote, from its `step_finished` event.
#[cfg(test)]
fn rows(events: &[Value], model: &str) -> Value {
    let finished = events
        .iter()
        .find(|event| event["type"] == "step_finished" && event["model"] == model)
        .unwrap_or_else(|| panic!("no step of `{model}`: {events:?}"));
    assert_eq!(finished["status"], "succeeded", "{finished}");
    finished["rows"].clone()
}

#[test]
fn mg_req_0452_run_loads_file_sources() {
    if !has_extensions() {
        return;
    }
    let (events, code, stderr) = run(&file_source("file-source-run"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(rows(&events, "intermediate.orders"), 3);
    // The renamed column is told to a person, not with `--json` (MG-REQ-1128.4).
    let told = "orders/b.csv: Amount is stored as Amount_1, because amount exists";
    assert!(!stderr.contains(told), "{stderr}");
    let ran = mergus(&file_source("file-source-told"), &["run"]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert!(
        format!("{}{}", ran.stdout, ran.stderr).contains(told),
        "{}{}",
        ran.stdout,
        ran.stderr
    );
}

/// Declares the loaded table `raw.<table>` of `root` and the model `intermediate.<table>`, which
/// gives its `columns`.
#[cfg(test)]
fn reads_all(root: &Path, table: &str, columns: &[&str]) {
    let raw = format!("raw.{table}");
    let sql = sql!("SELECT * FROM {table}", table = quote_identifier(table));
    let model = WrittenModel::sql(
        &format!("intermediate.{table}"),
        &[&raw],
        columns,
        sql.as_str(),
    );
    declare(root, &[WrittenModel::external(&raw, columns), model]);
}

/// A new project for the test `name` whose model reads a source of two CSV files, one with a
/// column that differs from another only in case.
#[cfg(test)]
fn file_source(name: &str) -> PathBuf {
    let root = new_project(name);
    let source = "kind = \"files\"\nlocation = \"data/exports\"\n\
                  \n[tables.orders]\npath = \"orders/*.csv\"\nformat = \"csv\"\nkey = \"order_id\"\n";
    write(&root.join("code/sources").join("exports.toml"), source);
    let orders = root.join("data").join("exports").join("orders");
    RealFileSystem.create_dir_all(&orders).unwrap();
    write(&orders.join("a.csv"), "order_id,amount\n1,10\n2,20\n");
    write(&orders.join("b.csv"), "order_id,Amount,amount\n3,30,31\n");
    let columns = [
        "order_id: int64",
        "amount: int64",
        "Amount_1: int64",
        "_source_file: string",
    ];
    reads_all(&root, "orders", &columns);
    root
}

#[test]
fn mg_req_0462_5_run_tells_the_sheets_that_nothing_reads() {
    if !has_extensions() {
        return;
    }
    let root = workbook("excel-run", "");
    let ran = mergus(&root, &["run"]);
    let output = format!("{}{}", ran.stdout, ran.stderr);
    assert_eq!(ran.code, Some(0), "{output}");
    let line = "2026.xlsx: sheet `Febrero` holds a table that nothing reads; to add it to \
                `january`, set `sheet = [\"Enero\",\"Febrero\"]`";
    assert!(output.contains(line), "{output}");
    // Said by the load that read the file, once.
    let again = mergus(&root, &["run"]);
    let output = format!("{}{}", again.stdout, again.stderr);
    assert_eq!(again.code, Some(0), "{output}");
    assert!(!output.contains("Febrero"), "{output}");

    // Another table of the project reads the sheet, in a source of its own.
    let other = "kind = \"files\"\nlocation = \"data\"\n\
                 \n[tables.february]\npath = \"books/*.xlsx\"\nformat = \"excel\"\n\
                 sheet = \"Feb*\"\n";
    let ran = mergus(&workbook("excel-both", other), &["run"]);
    let output = format!("{}{}", ran.stdout, ran.stderr);
    assert_eq!(ran.code, Some(0), "{output}");
    assert!(!output.contains("Febrero"), "{output}");
}

/// A new project for the test `name` whose model reads one sheet of a workbook of several, with
/// `other` as a second source when it is not empty.
#[cfg(test)]
fn workbook(name: &str, other: &str) -> PathBuf {
    let root = new_project(name);
    let source = "kind = \"files\"\nlocation = \"data/books\"\n\
                  \n[tables.january]\npath = \"*.xlsx\"\nformat = \"excel\"\nsheet = \"Enero\"\n";
    write(&root.join("code/sources").join("books.toml"), source);
    if !other.is_empty() {
        write(&root.join("code/sources").join("other.toml"), other);
    }
    let books = root.join("data").join("books");
    RealFileSystem.create_dir_all(&books).unwrap();
    let made = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../mergus-source/tests/source/excel/workbooks/openpyxl/meses.xlsx");
    let bytes = RealFileSystem.read(&made).unwrap();
    RealFileSystem
        .write(&books.join("2026.xlsx"), &bytes)
        .unwrap();
    let columns = [
        "id: int64",
        "Monto: int64",
        "_source_sheet: string",
        "_source_row: int64",
    ];
    reads_all(&root, "january", &columns);
    root
}
