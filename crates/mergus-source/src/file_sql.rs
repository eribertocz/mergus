//! The SQL that reads one file of a file table: the table function of its format and its
//! options, every value bound, and the casts to the raw types (MG-REQ-0007, MG-REQ-0454).

use mergus_ports::{SqlText, SqlValue, quote_identifier, quote_integer, sql};

use crate::file_options::FileFormat;
use crate::file_read::{Dialect, FileColumn, FileScan, ReadColumn};
use crate::file_types::{sql_type, witness};

/// The table function that reads the file of `scan`, and its bound values. `types`, for a
/// CSV file, gives the type of each field in order (MG-REQ-0456.3).
pub(crate) fn source(
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    types: Option<&[String]>,
) -> (SqlText, Vec<SqlValue>) {
    let path = SqlValue::Text(scan.path.to_string_lossy().into_owned());
    match scan.format {
        FileFormat::Csv => {
            let (mut options, mut params) = csv_options(scan, dialect);
            params.insert(0, path);
            if let Some(types) = types {
                options.push(&sql!(", types = string_split(?, '|')"));
                params.push(SqlValue::Text(types.join("|")));
            }
            (sql!("read_csv(?{options})", options), params)
        }
        FileFormat::Json => {
            let format = if scan.json_array {
                "array"
            } else {
                "newline_delimited"
            };
            (
                sql!(
                    "read_json(?, format = ?, records = true, sample_size = -1, \
                     hive_partitioning = false)"
                ),
                vec![path, SqlValue::Text(format.to_owned())],
            )
        }
        // An Excel file never comes here: `excel` reads it. DuckDB would refuse it by its content.
        FileFormat::Parquet | FileFormat::Excel => (
            sql!("read_parquet(?, hive_partitioning = false)"),
            vec![path],
        ),
    }
}

/// The `read_csv` of the file of a CSV `scan` with header in `dialect`, read without header
/// and as text, so that its first row is the header as the file writes it, and its bound
/// values.
pub(crate) fn header_source(scan: FileScan<'_>, dialect: &Dialect) -> (SqlText, Vec<SqlValue>) {
    let mut plain = dialect.clone();
    plain.header = false;
    let (mut options, mut params) = csv_options(scan, Some(&plain));
    options.push(&sql!(", all_varchar = true"));
    params.insert(0, SqlValue::Text(scan.path.to_string_lossy().into_owned()));
    (sql!("read_csv(?{options})", options), params)
}

/// The `read_json_objects` of the file of a JSON `scan`, one JSON value per record, and its
/// bound values.
pub(crate) fn objects_source(scan: FileScan<'_>) -> (SqlText, Vec<SqlValue>) {
    let format = if scan.json_array {
        "array"
    } else {
        "newline_delimited"
    };
    (
        sql!("read_json_objects(?, format = ?)"),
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
) -> (SqlText, Vec<SqlValue>) {
    let mut options = sql!(
        ", sample_size = -1, skip = 0, strict_mode = true, ignore_errors = false, \
         hive_partitioning = false"
    );
    let mut params = Vec::new();
    let mut set = |name: SqlText, value: SqlValue| {
        options.push(&sql!(", {name} = ?", name));
        params.push(value);
    };
    let csv = scan.csv;
    let text = |value: &str| SqlValue::Text(value.to_owned());
    match dialect {
        Some(dialect) => {
            set(sql!("delim"), text(&dialect.delimiter));
            set(sql!("quote"), text(&dialect.quote));
            set(sql!("escape"), text(&dialect.escape));
            set(sql!("header"), SqlValue::Boolean(dialect.header));
        }
        None => {
            let keys = [
                (sql!("delim"), &csv.delimiter),
                (sql!("quote"), &csv.quote),
                (sql!("escape"), &csv.escape),
            ];
            for (name, value) in keys {
                if let Some(value) = value {
                    set(name, text(value));
                }
            }
            if let Some(header) = csv.header {
                set(sql!("header"), SqlValue::Boolean(header));
            }
        }
    }
    set(sql!("encoding"), text(&csv.encoding));
    if let Some(null) = &csv.null {
        set(sql!("nullstr"), text(null));
    }
    if let (Some(names), Some(false)) = (&csv.names, dialect.map(|dialect| dialect.header)) {
        // Raw names hold no `,` (MG-REQ-0305).
        options.push(&sql!(", names = string_split(?, ',')"));
        params.push(text(&names.join(",")));
    }
    (options, params)
}

/// The selected columns, each cast to its raw type and named by its raw name, and the
/// expression that gives the position in `columns` of the first column of a row whose value
/// does not fit its raw type: one that does not cast, or whose cast loses what [`witness`]
/// keeps (MG-REQ-0454). A position, not the name, so that no column name is ever written
/// into SQL as text (MG-REQ-0305.1). Fails with the type that cannot be written into SQL.
pub(crate) fn selection(columns: &[ReadColumn]) -> Result<(SqlText, SqlText), String> {
    let mut selected = Vec::new();
    let mut bad = Vec::new();
    for (position, column) in columns.iter().enumerate() {
        let field = quote_identifier(&column.name);
        let raw = quote_identifier(&column.raw);
        let target = sql_type(&column.data_type).ok_or_else(|| column.data_type.clone())?;
        if column.file_type == column.data_type {
            selected.push(sql!("{field} AS {raw}", field, raw));
            continue;
        }
        let cast = sql!("TRY_CAST({field} AS {target})", field, target);
        let mut lost = sql!("{cast} IS NULL", cast);
        if let Some(wide) = witness(&column.data_type) {
            lost.push(&sql!(
                " OR TRY_CAST({cast} AS {wide}) IS DISTINCT FROM TRY_CAST({field} AS {wide})",
                cast,
                wide,
                field
            ));
        }
        bad.push(sql!(
            "WHEN {field} IS NOT NULL AND ({lost}) THEN {position}",
            field,
            lost,
            position = quote_integer(position)
        ));
        selected.push(sql!("{cast} AS {raw}", cast, raw));
    }
    let bad = if bad.is_empty() {
        sql!("CAST(NULL AS BIGINT)")
    } else {
        sql!("CASE {cases} END", cases = SqlText::join(bad, &sql!(" ")))
    };
    Ok((SqlText::join(selected, &sql!(", ")), bad))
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
