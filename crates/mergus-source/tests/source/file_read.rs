//! Files read by DuckDB, strictly and with the names they write (MG-REQ-0454, MG-REQ-0455,
//! MG-REQ-0456).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Schema};
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, FileSystem, SqlValue, sql};
use mergus_sim::{DatabaseFaults, SimDatabase};
use mergus_source::{
    CsvOptions, Dialect, FileColumn, FileFormat, FileReadError, FileScan, ReadColumn, file_columns,
    json_layout, read_file, sniff_dialect,
};

/// The path of the file `name` of these tests.
#[cfg(test)]
fn at(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("source-file-read");
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// The file `name` with `contents`.
#[cfg(test)]
fn written(name: &str, contents: &str) -> PathBuf {
    let path = at(name);
    RealFileSystem.write(&path, contents.as_bytes()).unwrap();
    path
}

#[cfg(test)]
fn connection() -> Box<dyn DatabaseConnection> {
    RealDatabase::new(&at("cache"))
        .connect(&DatabaseLocation::InMemory)
        .unwrap()
}

/// The names `scan` gives to `keep`, and the columns it finds when each is kept.
#[cfg(test)]
fn found(scan: FileScan<'_>, dialect: Option<&Dialect>) -> (Vec<String>, Vec<FileColumn>) {
    let mut names = Vec::new();
    let mut keep = |given: &[String]| {
        names = given.to_vec();
        vec![true; given.len()]
    };
    let columns = file_columns(connection().as_mut(), scan, dialect, &mut keep).unwrap();
    (names, columns)
}

/// The rows of `scan`, each of `columns` read as the type beside it, as text; the message of a
/// refused file.
#[cfg(test)]
fn rows(
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    fields: &[FileColumn],
    types: &[&str],
) -> Result<Vec<String>, String> {
    let columns: Vec<ReadColumn> = fields
        .iter()
        .zip(types)
        .enumerate()
        .map(|(index, (field, data_type))| ReadColumn {
            name: field.name.clone(),
            file_type: field.data_type.clone(),
            raw: format!("raw_{index}"),
            data_type: (*data_type).to_owned(),
        })
        .collect();
    let mut rows = Vec::new();
    let read = read_file(
        connection().as_mut(),
        scan,
        dialect,
        (fields, &columns),
        &mut |batch| {
            let schema = batch.schema();
            for (index, field) in schema.fields().iter().enumerate() {
                assert_eq!(*field.name(), format!("raw_{index}"));
            }
            let texts: Vec<_> = batch
                .columns()
                .iter()
                .map(|column| cast(column, &DataType::Utf8).unwrap())
                .collect();
            for row in 0..batch.num_rows() {
                let values = texts.iter().map(|text| text.as_string::<i32>().value(row));
                rows.push(values.collect::<Vec<_>>().join("|"));
            }
            Ok(())
        },
    );
    match read {
        Ok(()) => Ok(rows),
        Err(FileReadError::Malformed { message, .. }) => Err(message.to_string()),
        Err(error) => panic!("{error}"),
    }
}

/// The names and the types of `columns`.
#[cfg(test)]
fn typed(columns: &[FileColumn]) -> Vec<(&str, &str)> {
    columns
        .iter()
        .map(|column| (column.name.as_str(), column.data_type.as_str()))
        .collect()
}

#[test]
fn mg_req_0454_mg_req_0455_a_csv_file_is_read_with_its_own_names() {
    let path = written("names.csv", "a;A;n\nx;1;2\ny;3;4\n");
    let csv = CsvOptions {
        delimiter: Some(";".to_owned()),
        quote: Some("\"".to_owned()),
        escape: Some("\"".to_owned()),
        header: Some(true),
        encoding: "utf-8".to_owned(),
        ..CsvOptions::default()
    };
    let scan = FileScan {
        path: &path,
        relative: "names.csv",
        format: FileFormat::Csv,
        csv: &csv,
        json_array: false,
    };
    let dialect = sniff_dialect(connection().as_mut(), scan).unwrap();
    assert_eq!((dialect.delimiter.as_str(), dialect.header), (";", true));
    // DuckDB names the second column `A_1`: the file says `A`.
    let (names, fields) = found(scan, Some(&dialect));
    assert_eq!(names, ["a", "A", "n"]);
    assert_eq!(
        typed(&fields),
        [("a", "VARCHAR"), ("A_1", "BIGINT"), ("n", "BIGINT")]
    );
    assert!(fields.iter().all(|field| field.has_values));
    let read = |types: &[&str]| rows(scan, Some(&dialect), &fields, types);
    let expected = ["x|1|2", "y|3|4"].map(str::to_owned);
    assert_eq!(read(&["VARCHAR", "BIGINT", "INTEGER"]), Ok(expected.into()));
    let refused = read(&["BIGINT", "BIGINT", "BIGINT"]).unwrap_err();
    assert!(refused.contains("record 1"), "{refused}");
    assert!(refused.contains("`raw_0`"), "{refused}");
}

#[test]
fn mg_req_0454_2_mg_req_0455_json_lines_and_an_array_are_read() {
    let lines = "{\"k\": 1, \"K\": \"x\"}\n{\"k\": 2, \"K\": \"y\"}\n";
    let array = "[\n{\"k\": 1, \"K\": \"x\"},\n{\"k\": 2, \"K\": \"y\"}\n]\n";
    for (name, contents, is_array) in [("l.json", lines, false), ("a.json", array, true)] {
        let path = written(name, contents);
        let csv = CsvOptions::default();
        let scan = FileScan {
            path: &path,
            relative: name,
            format: FileFormat::Json,
            csv: &csv,
            json_array: false,
        };
        let json_array = json_layout(connection().as_mut(), scan).unwrap();
        assert_eq!(json_array, is_array, "{name}");
        let scan = FileScan { json_array, ..scan };
        let (names, fields) = found(scan, None);
        assert_eq!(names, ["k", "K"], "{name}");
        let read = rows(scan, None, &fields, &["BIGINT", "VARCHAR"]);
        assert_eq!(read, Ok(vec!["1|x".to_owned(), "2|y".to_owned()]), "{name}");
    }
}

#[test]
fn mg_req_0454_mg_req_0455_a_parquet_file_is_read_with_the_names_of_its_footer() {
    let path = at("footer.parquet");
    let copy =
        sql!("COPY (SELECT 1 AS a, {'x': 1, 'y': 2} AS s, 'z' AS a_1) TO ? (FORMAT parquet)");
    let to = SqlValue::Text(path.to_string_lossy().into_owned());
    connection().execute(&copy, &[to]).unwrap();
    let csv = CsvOptions::default();
    let scan = FileScan {
        path: &path,
        relative: "footer.parquet",
        format: FileFormat::Parquet,
        csv: &csv,
        json_array: false,
    };
    // `a_1` may be a second `a` that DuckDB renamed: the footer says it is not.
    let (names, fields) = found(scan, None);
    assert_eq!(names, ["a", "s", "a_1"]);
    let read = rows(
        scan,
        None,
        &[fields[0].clone(), fields[2].clone()],
        &["BIGINT", "VARCHAR"],
    );
    assert_eq!(read, Ok(vec!["1|z".to_owned()]));
}

#[test]
fn mg_req_0454_the_record_of_a_later_batch_is_named() {
    let mut contents = "n\n".to_owned();
    for record in 1..=5_000 {
        let value = if record == 4_500 { "x" } else { "1" };
        contents.push_str(value);
        contents.push('\n');
    }
    let path = written("later.csv", &contents);
    let csv = CsvOptions {
        header: Some(true),
        encoding: "utf-8".to_owned(),
        ..CsvOptions::default()
    };
    let scan = csv_scan(&path, &csv);
    let dialect = sniff_dialect(connection().as_mut(), scan).unwrap();
    let (_, fields) = found(scan, Some(&dialect));
    let refused = rows(scan, Some(&dialect), &fields, &["BIGINT"]).unwrap_err();
    assert!(refused.contains("record 4500"), "{refused}");
}

#[test]
fn mg_req_0454_a_file_without_header_has_as_many_fields_as_names() {
    let path = written("no_header.csv", "1,2\n3,4\n");
    let refused = |names: &[&str]| {
        let csv = CsvOptions {
            header: Some(false),
            names: Some(names.iter().map(ToString::to_string).collect()),
            encoding: "utf-8".to_owned(),
            ..CsvOptions::default()
        };
        let scan = csv_scan(&path, &csv);
        let mut connection = connection();
        let dialect = sniff_dialect(connection.as_mut(), scan).unwrap();
        let mut keep = |given: &[String]| vec![true; given.len()];
        file_columns(connection.as_mut(), scan, Some(&dialect), &mut keep)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default()
    };
    assert_eq!(refused(&["a", "b"]), "");
    let said = "its records have 2 fields and `names` gives 1";
    let few = refused(&["a"]);
    assert!(few.contains(said), "{few}");
    // What DuckDB says of the file is of the file, which the message names.
    let many = refused(&["a", "b", "c"]);
    assert!(many.starts_with("file `any.csv` cannot be read"), "{many}");
}

#[test]
fn mg_req_0454_1_a_file_of_no_dialect_is_refused() {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let path = Path::new("none.csv");
    let options = CsvOptions::default();
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    // The first read tells the statement, which the second answers with no row.
    assert!(sniff_dialect(connection.as_mut(), csv_scan(path, &options)).is_err());
    let (asked, params) = database.queried().remove(0);
    let empty = RecordBatch::new_empty(Arc::new(Schema::empty()));
    database.record_query(asked, params, vec![empty]);
    let refused = sniff_dialect(connection.as_mut(), csv_scan(path, &options)).unwrap_err();
    assert!(refused.to_string().contains("no CSV dialect"), "{refused}");
}

/// The scan of the CSV file at `path`.
#[cfg(test)]
fn csv_scan<'a>(path: &'a Path, csv: &'a CsvOptions) -> FileScan<'a> {
    FileScan {
        path,
        relative: "any.csv",
        format: FileFormat::Csv,
        csv,
        json_array: false,
    }
}
