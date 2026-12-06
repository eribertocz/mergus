//! The SQL that reads one file of a file table: the table function of its format and its
//! options, every value bound, and the casts to the raw types (MG-REQ-0007, MG-REQ-0454).

use mergus_ports::{SqlValue, quote_identifier};

use crate::file_options::FileFormat;
use crate::file_read::{Dialect, FileColumn, FileScan, ReadColumn};
use crate::file_types::{sql_type, witness};

/// A raw name as an SQL string literal: raw names match `^[a-z][a-z0-9_]*$`, so they hold
/// no quote; any other character is dropped.
fn sql_text(raw: &str) -> String {
    let kept: String = raw
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    format!("'{kept}'")
}

/// The table function that reads the file of `scan`, and its bound values. `types`, for a
/// CSV file, gives the type of each field in order (MG-REQ-0456.3).
pub(crate) fn source(
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    types: Option<&[String]>,
) -> (String, Vec<SqlValue>) {
    let path = SqlValue::Text(scan.path.to_string_lossy().into_owned());
    match scan.format {
        FileFormat::Csv => {
            let (mut options, mut params) = csv_options(scan, dialect);
            params.insert(0, path);
            if let Some(types) = types {
                options.push_str(", types = string_split(?, '|')");
                params.push(SqlValue::Text(types.join("|")));
            }
            (format!("read_csv(?{options})"), params)
        }
        FileFormat::Json => {
            let format = if scan.json_array {
                "array"
            } else {
                "newline_delimited"
            };
            (
                "read_json(?, format = ?, records = true, sample_size = -1, \
                 hive_partitioning = false)"
                    .to_owned(),
                vec![path, SqlValue::Text(format.to_owned())],
            )
        }
        FileFormat::Parquet => (
            "read_parquet(?, hive_partitioning = false)".to_owned(),
            vec![path],
        ),
    }
}

/// The `read_csv` of the file of a CSV `scan` with header in `dialect`, read without header
/// and as text, so that its first row is the header as the file writes it, and its bound
/// values.
pub(crate) fn header_source(scan: FileScan<'_>, dialect: &Dialect) -> (String, Vec<SqlValue>) {
    let mut plain = dialect.clone();
    plain.header = false;
    let (mut options, mut params) = csv_options(scan, Some(&plain));
    options.push_str(", all_varchar = true");
    params.insert(0, SqlValue::Text(scan.path.to_string_lossy().into_owned()));
    (format!("read_csv(?{options})"), params)
}

/// The `read_json_objects` of the file of a JSON `scan`, one JSON value per record, and its
/// bound values.
pub(crate) fn objects_source(scan: FileScan<'_>) -> (String, Vec<SqlValue>) {
    let format = if scan.json_array {
        "array"
    } else {
        "newline_delimited"
    };
    (
        "read_json_objects(?, format = ?)".to_owned(),
        vec![
            SqlValue::Text(scan.path.to_string_lossy().into_owned()),
            SqlValue::Text(format.to_owned()),
        ],
    )
}

/// The options of `read_csv` or `sniff_csv` after the path, and their bound values: the
/// dialect when known, else the keys that are set, and the declared `names` of files without
/// header; the sniffer reads the whole file, and nothing is ever skipped.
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
    if let (Some(names), Some(false)) = (&csv.names, dialect.map(|dialect| dialect.header)) {
        // Raw names hold no `,` (MG-REQ-0305).
        options.push_str(", names = string_split(?, ',')");
        params.push(text(&names.join(",")));
    }
    (options, params)
}

/// The selected columns, each cast to its raw type and named by its raw name, and the
/// expression that names the first column of a row whose value does not fit its raw type:
/// one that does not cast, or whose cast loses what [`witness`] keeps (MG-REQ-0454). Fails
/// with the type that cannot be written into SQL.
pub(crate) fn selection(columns: &[ReadColumn]) -> Result<(String, String), String> {
    let mut selected = Vec::new();
    let mut bad = Vec::new();
    for column in columns {
        let field = quote_identifier(&column.name);
        let raw = quote_identifier(&column.raw);
        let target = sql_type(&column.data_type).ok_or_else(|| column.data_type.clone())?;
        if column.file_type == column.data_type {
            selected.push(format!("{field} AS {raw}"));
            continue;
        }
        let cast = format!("TRY_CAST({field} AS {target})");
        let mut lost = format!("{cast} IS NULL");
        if let Some(wide) = witness(target) {
            lost.push_str(&format!(
                " OR TRY_CAST({cast} AS {wide}) IS DISTINCT FROM TRY_CAST({field} AS {wide})"
            ));
        }
        bad.push(format!(
            "WHEN {field} IS NOT NULL AND ({lost}) THEN {}",
            sql_text(&column.raw)
        ));
        selected.push(format!("{cast} AS {raw}"));
    }
    let bad = if bad.is_empty() {
        "CAST(NULL AS VARCHAR)".to_owned()
    } else {
        format!("CASE {} END", bad.join(" "))
    };
    Ok((selected.join(", "), bad))
}

/// The columns to read and, for a CSV file, the type of each of its `fields` in order: a
/// field read into `VARCHAR` is read as its text, never through another type, and the others
/// with the type the file gives (MG-REQ-0456.1).
pub(crate) fn csv_types(
    format: FileFormat,
    fields: &[FileColumn],
    columns: &[ReadColumn],
) -> (Vec<ReadColumn>, Option<Vec<String>>) {
    let mut columns = columns.to_vec();
    if format != FileFormat::Csv {
        return (columns, None);
    }
    let mut types = Vec::with_capacity(fields.len());
    for field in fields {
        match columns.iter_mut().find(|read| read.name == field.name) {
            Some(read) if read.data_type == "VARCHAR" => {
                read.file_type.clone_from(&read.data_type);
                types.push(read.data_type.clone());
            }
            _ => types.push(field.data_type.clone()),
        }
    }
    (columns, Some(types))
}
