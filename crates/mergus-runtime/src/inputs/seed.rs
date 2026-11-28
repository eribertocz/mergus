//! A seed's CSV, parsed, then cast to its declared types in a DuckDB session (MG-REQ-0645).

use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, StringArray};
use arrow::compute::concat_batches;
use arrow::datatypes::{DataType, Field, Schema};
use mergus_ports::{Database, DatabaseLocation, ResultColumn};
use mergus_project::Seed;

/// The table of the session that holds the values as text.
const TEXT: &str = "seed_text";

/// The table of the session that holds the values in their declared types.
const TYPED: &str = "seed_typed";

/// One value of a CSV record: `None` for an empty value that is not quoted.
type Value = Option<String>;

/// The rows of `seed`, whose file holds `bytes`, in its declared types: each line after the
/// header, when it has one, is a record, its values in the order of the declared columns.
/// An empty value that is not quoted is `NULL`.
///
/// # Errors
///
/// Fails with a message when the file is not UTF-8 text, a quoted value is not closed, a
/// record does not have one value per column, or a value cannot be cast to its type.
pub(crate) fn typed(
    database: &dyn Database,
    seed: &Seed,
    bytes: &[u8],
) -> Result<RecordBatch, String> {
    let shown = |detail: String| format!("seed `{}` ({}): {detail}", seed.name, seed.path);
    let text = std::str::from_utf8(bytes).map_err(|error| shown(error.to_string()))?;
    let delimiter = seed.delimiter.chars().next().unwrap_or(',');
    let mut records = records(text, delimiter).map_err(&shown)?;
    if seed.header && !records.is_empty() {
        records.remove(0);
    }
    let width = seed.columns.len();
    if let Some(position) = records.iter().position(|record| record.len() != width) {
        let line = position + 1 + usize::from(seed.header);
        let found = records[position].len();
        return Err(shown(format!(
            "record {line} has {found} values, and the seed declares {width} columns"
        )));
    }
    cast(database, &seed.columns, &records).map_err(shown)
}

/// The records of `text`, each a list of values separated by `delimiter`, as RFC 4180 reads
/// them: a value in double quotes may hold the delimiter, a line break and `""`, a quote.
/// Empty lines are skipped.
fn records(text: &str, delimiter: char) -> Result<Vec<Vec<Value>>, String> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let (mut quoted, mut in_quotes, mut started) = (false, false, false);
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        if in_quotes {
            match next {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                other => field.push(other),
            }
            continue;
        }
        match next {
            '"' if field.is_empty() && !quoted => (in_quotes, quoted, started) = (true, true, true),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                if started {
                    record.push(value(&mut field, &mut quoted));
                    records.push(std::mem::take(&mut record));
                }
                started = false;
            }
            other if other == delimiter => {
                record.push(value(&mut field, &mut quoted));
                started = true;
            }
            other => {
                field.push(other);
                started = true;
            }
        }
    }
    if in_quotes {
        return Err("a quoted value is not closed".to_owned());
    }
    if started {
        record.push(value(&mut field, &mut quoted));
        records.push(record);
    }
    Ok(records)
}

/// The value read into `field`, which is then empty again.
fn value(field: &mut String, quoted: &mut bool) -> Value {
    let text = std::mem::take(field);
    let was_quoted = std::mem::take(quoted);
    (was_quoted || !text.is_empty()).then_some(text)
}

/// `records` cast to the types of `columns` by DuckDB: appended as text to one table of an
/// in-memory session, then inserted into a table of the declared types.
fn cast(
    database: &dyn Database,
    columns: &[ResultColumn],
    records: &[Vec<Value>],
) -> Result<RecordBatch, String> {
    let failed = |error: mergus_ports::PortError| error.to_string();
    let as_text: Vec<ResultColumn> = columns
        .iter()
        .map(|column| ResultColumn {
            name: column.name.clone(),
            data_type: "VARCHAR".to_owned(),
        })
        .collect();
    let mut session = database
        .connect(&DatabaseLocation::InMemory)
        .map_err(failed)?;
    session
        .create_empty_table(None, TEXT, &as_text)
        .map_err(failed)?;
    session
        .create_empty_table(None, TYPED, columns)
        .map_err(failed)?;
    // Without records, one row of NULLs gives DuckDB a batch, and so the Arrow types of the
    // columns; it is dropped below.
    let placeholder = [vec![None; columns.len()]];
    let appended = if records.is_empty() {
        &placeholder[..]
    } else {
        records
    };
    session
        .append_arrow(TEXT, &text_batch(columns, appended)?)
        .map_err(failed)?;
    // Both names are the constants above; DuckDB casts each text to the column's type.
    session
        .execute("INSERT INTO seed_typed SELECT * FROM seed_text", &[])
        .map_err(failed)?;
    let batches = session
        .query_arrow("SELECT * FROM seed_typed", &[])
        .map_err(failed)?;
    let Some(first) = batches.first() else {
        return Err("DuckDB returned no batch for the seed".to_owned());
    };
    let rows = concat_batches(&first.schema(), &batches).map_err(|error| error.to_string())?;
    Ok(if records.is_empty() {
        rows.slice(0, 0)
    } else {
        rows
    })
}

/// `records` as one batch of text columns named after `columns`.
fn text_batch(columns: &[ResultColumn], records: &[Vec<Value>]) -> Result<RecordBatch, String> {
    let fields: Vec<Field> = columns
        .iter()
        .map(|column| Field::new(&column.name, DataType::Utf8, true))
        .collect();
    let arrays: Vec<ArrayRef> = (0..columns.len())
        .map(|index| {
            let values = records
                .iter()
                .map(|record| record.get(index).cloned().flatten());
            Arc::new(values.collect::<StringArray>()) as ArrayRef
        })
        .collect();
    RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::records;

    fn values(text: &str, delimiter: char) -> Vec<Vec<Option<String>>> {
        records(text, delimiter).unwrap()
    }

    #[test]
    fn quoted_values_hold_delimiters_quotes_and_line_breaks() {
        let read = values("a;\"b;c\"\r\n\"say \"\"hi\"\"\";\"x\ny\"\n\n;\"\"\n", ';');
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            read,
            [
                vec![some("a"), some("b;c")],
                vec![some("say \"hi\""), some("x\ny")],
                vec![None, some("")],
            ]
        );
    }

    #[test]
    fn an_unclosed_quote_is_refused() {
        assert!(records("a,\"b\n", ',').is_err());
    }

    #[test]
    fn a_last_line_without_a_line_break_is_a_record() {
        assert_eq!(values("a,b", ',').len(), 1);
    }
}
