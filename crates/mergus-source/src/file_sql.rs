//! The SQL that reads one file of a file table: the table function of its format and its
//! options, every value bound (MG-REQ-0007, MG-REQ-0454).

use mergus_ports::SqlValue;

use crate::file_options::FileFormat;
use crate::file_read::{Dialect, FileScan};

/// A raw name as an SQL string literal: raw names match `^[a-z][a-z0-9_]*$`, so they hold
/// no quote; any other character is dropped.
pub(crate) fn sql_text(raw: &str) -> String {
    let kept: String = raw
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    format!("'{kept}'")
}

/// The name DuckDB gives the column `name` of the file: for a CSV file without header and
/// with `names`, `column<i>` at its position.
pub(crate) fn in_file(scan: FileScan<'_>, dialect: Option<&Dialect>, name: &str) -> String {
    match (scan.csv.names.as_ref(), dialect) {
        (Some(names), Some(dialect)) if !dialect.header => names
            .iter()
            .position(|declared| declared == name)
            .map_or_else(|| name.to_owned(), |index| format!("column{index}")),
        _ => name.to_owned(),
    }
}

/// The table function that reads the file of `scan`, and its bound values.
pub(crate) fn source(scan: FileScan<'_>, dialect: Option<&Dialect>) -> (String, Vec<SqlValue>) {
    let path = SqlValue::Text(scan.path.to_string_lossy().into_owned());
    match scan.format {
        FileFormat::Csv => {
            let (options, mut params) = csv_options(scan, dialect);
            params.insert(0, path);
            (format!("read_csv(?{options})"), params)
        }
        FileFormat::Json => (
            "read_json(?, format = 'auto', records = true, sample_size = -1, \
             hive_partitioning = false)"
                .to_owned(),
            vec![path],
        ),
        FileFormat::Parquet => (
            "read_parquet(?, hive_partitioning = false)".to_owned(),
            vec![path],
        ),
    }
}

/// The options of `read_csv` or `sniff_csv` after the path, and their bound values: the
/// dialect when known, else the keys that are set; the sniffer reads the whole file, and
/// nothing is ever skipped.
pub(crate) fn csv_options(
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
) -> (String, Vec<SqlValue>) {
    let mut options = String::from(
        ", sample_size = -1, skip = 0, strict_mode = true, ignore_errors = false, \
         hive_partitioning = false",
    );
    let mut params = Vec::new();
    let mut set = |name: &str, value: SqlValue| {
        options.push_str(&format!(", {name} = ?"));
        params.push(value);
    };
    let csv = scan.csv;
    let text = |value: &str| SqlValue::Text(value.to_owned());
    match dialect {
        Some(dialect) => {
            set("delim", text(&dialect.delimiter));
            set("quote", text(&dialect.quote));
            set("escape", text(&dialect.escape));
            set("header", SqlValue::Boolean(dialect.header));
        }
        None => {
            let keys = [
                ("delim", &csv.delimiter),
                ("quote", &csv.quote),
                ("escape", &csv.escape),
            ];
            for (name, value) in keys {
                if let Some(value) = value {
                    set(name, text(value));
                }
            }
            if let Some(header) = csv.header {
                set("header", SqlValue::Boolean(header));
            }
        }
    }
    set("encoding", text(&csv.encoding));
    if let Some(null) = &csv.null {
        set("nullstr", text(null));
    }
    (options, params)
}
