//! MG-REQ-0105: transformations end to end. Each directory of `tests/slt/` is a project and
//! the `sqllogictest` file of its name: the real binary runs the project, then the queries of
//! the file read what each model gave, as the table of its name.
//!
//! A project that uses raw needs the DuckDB extensions, and one with a `.py` model needs an
//! interpreter with `polars`. Without them its case is skipped when `CI` is unset; in CI it
//! fails instead.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::datatypes::DataType;
use arrow::ipc::reader::FileReader;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealPython};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Environment, FileSystem, PortError, Python,
    ResultColumn,
};
use sqllogictest::{DB, DBOutput, DefaultColumnType, Runner};

use crate::support::{has_extensions, new_project, run, write};

/// The results of a run, as tables of an in-memory DuckDB.
struct Results(Box<dyn DatabaseConnection>);

/// The type `sqllogictest` gives the DuckDB type `name`.
#[cfg(test)]
fn column_type(name: &str) -> DefaultColumnType {
    match name {
        "VARCHAR" => DefaultColumnType::Text,
        "FLOAT" | "DOUBLE" => DefaultColumnType::FloatingPoint,
        name if name.ends_with("INT") || name == "INTEGER" => DefaultColumnType::Integer,
        name if name.starts_with("DECIMAL") => DefaultColumnType::FloatingPoint,
        _ => DefaultColumnType::Any,
    }
}

/// The DuckDB type that holds the Arrow type `found`, one the cases use.
#[cfg(test)]
fn storage_type(found: &DataType) -> String {
    match found {
        DataType::Boolean => "BOOLEAN".to_owned(),
        DataType::Int32 => "INTEGER".to_owned(),
        DataType::Int64 => "BIGINT".to_owned(),
        DataType::Float64 => "DOUBLE".to_owned(),
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => "VARCHAR".to_owned(),
        DataType::Date32 => "DATE".to_owned(),
        DataType::Decimal128(precision, scale) => format!("DECIMAL({precision},{scale})"),
        other => panic!("no case uses the type {other}: add its DuckDB type here"),
    }
}

/// The values of `batch`, whose columns are all `VARCHAR`, row by row.
#[cfg(test)]
fn texts(batch: &RecordBatch) -> Vec<Vec<String>> {
    let text = |column: &dyn Array, row: usize| match column.as_string_opt::<i32>() {
        _ if column.is_null(row) => "NULL".to_owned(),
        Some(texts) if texts.value(row).is_empty() => "(empty)".to_owned(),
        Some(texts) => texts.value(row).to_owned(),
        None => panic!("{} is not text", column.data_type()),
    };
    (0..batch.num_rows())
        .map(|row| {
            batch
                .columns()
                .iter()
                .map(|column| text(column, row))
                .collect()
        })
        .collect()
}

impl DB for Results {
    type Error = PortError;
    type ColumnType = DefaultColumnType;

    fn run(&mut self, sql: &str) -> Result<DBOutput<DefaultColumnType>, PortError> {
        let columns = self.0.describe(sql, &[])?;
        // sql: the query of a `.slt` file of this repository, read whole as a subquery
        let shown = format!("SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({sql})");
        let batches = self.0.query_arrow(&shown, &[])?;
        Ok(DBOutput::Rows {
            types: columns
                .iter()
                .map(|column| column_type(&column.data_type))
                .collect(),
            rows: batches.iter().flat_map(texts).collect(),
        })
    }

    fn engine_name(&self) -> &'static str {
        "duckdb"
    }
}

/// `tests/slt/`, at the root of the repository.
#[cfg(test)]
fn cases() -> PathBuf {
    let krate = Path::new(env!("CARGO_MANIFEST_DIR"));
    krate.join("..").join("..").join("tests").join("slt")
}

/// Copies every file under `from` to the same place under `to`.
#[cfg(test)]
fn copy(from: &Path, to: &Path) {
    for entry in RealFileSystem.list_dir(from).unwrap() {
        let copied = to.join(entry.file_name().unwrap());
        if RealFileSystem.list_dir(&entry).is_ok() {
            copy(&entry, &copied);
        } else {
            let bytes = RealFileSystem.read(&entry).unwrap();
            write(&copied, &String::from_utf8(bytes).unwrap());
        }
    }
}

/// Runs the project at `root` and loads the result of each model into a table of its name.
#[cfg(test)]
fn results(root: &Path) -> Results {
    let (events, code, stderr) = run(root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let database = RealDatabase::new(&root.join("cache"));
    let mut tables = database.connect(&DatabaseLocation::InMemory).unwrap();
    let candidates = root.join(".mergus").join("work").join("candidates");
    for step in events
        .iter()
        .filter(|event| event["type"] == "step_finished")
    {
        let (model, id) = (&step["model"], &step["step_id"]);
        let (model, id) = (model.as_str().unwrap(), id.as_str().unwrap());
        let bytes = RealFileSystem
            .read(&candidates.join(id).join("result.arrow"))
            .unwrap();
        let reader = FileReader::try_new(Cursor::new(bytes), None).unwrap();
        for (number, batch) in reader.enumerate() {
            let batch = batch.unwrap();
            if number == 0 {
                let columns: Vec<ResultColumn> = batch
                    .schema()
                    .fields()
                    .iter()
                    .map(|field| ResultColumn {
                        name: field.name().clone(),
                        data_type: storage_type(field.data_type()),
                    })
                    .collect();
                tables.create_empty_table(None, model, &columns).unwrap();
            }
            tables.append_arrow(model, &batch).unwrap();
        }
    }
    Results(tables)
}

/// Whether the Python the run finds for the project at `root` imports `polars`.
#[cfg(test)]
fn has_polars(root: &Path) -> bool {
    let project = root.display().to_string();
    let command = mergus_security::python_command("python3", &[], &project, &RealEnvironment);
    let imports = RealPython::locate(None, root, command.env)
        .and_then(|python| python.run("import site\nsite.main()\nimport polars\n", &[], root))
        .is_ok_and(|output| output.code == Some(0));
    assert!(
        imports || RealEnvironment.var("CI").is_none(),
        "the Python of CI cannot import polars"
    );
    imports
}

/// Runs the case `name`, or skips it when what it needs is missing and `CI` is unset.
#[cfg(test)]
fn case(name: &str) {
    let source = cases().join(name);
    let scratch = new_project(&format!("slt-{name}"));
    let root = scratch.with_file_name(name);
    copy(&source, &root);
    let uses = |path: &str| RealFileSystem.exists(&root.join(path)).unwrap();
    if uses("seeds") && !has_extensions() || uses("models/regions.py") && !has_polars(&root) {
        return;
    }
    let mut runner = Runner::new(|| {
        let results = results(&root);
        async { Ok(results) }
    });
    let file = source.join(format!("{name}.slt"));
    if let Err(error) = runner.run_file(&file) {
        panic!("{}", error.display(false));
    }
}

#[test]
fn mg_req_0105_transformations_end_to_end() {
    for directory in RealFileSystem.list_dir(&cases()).unwrap() {
        case(directory.file_name().unwrap().to_str().unwrap());
    }
}
