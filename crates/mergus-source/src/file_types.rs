//! The raw types of the columns of a file table (MG-REQ-0456).

use arrow::array::{Array, AsArray};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_ports::{DatabaseConnection, PortError};

/// `data_type` when it can be written into SQL as a DuckDB type: it holds no quote other
/// than the double quotes of a field name, no `;` and no comment, and its parentheses
/// balance. `None` otherwise.
#[must_use]
pub fn sql_type(data_type: &str) -> Option<&str> {
    let mut depth = 0_i32;
    for character in data_type.chars() {
        match character {
            '(' => depth += 1,
            ')' => depth -= 1,
            '\'' | ';' | '\\' | '\n' | '\r' => return None,
            _ => {}
        }
        if depth < 0 {
            return None;
        }
    }
    let quotes = data_type.matches('"').count();
    let usable = depth == 0
        && quotes.is_multiple_of(2)
        && !data_type.contains("--")
        && !data_type.contains("/*")
        && !data_type.trim().is_empty();
    usable.then_some(data_type)
}

/// The narrowest type DuckDB casts both `left` and `right` to: the type DuckDB gives a
/// `UNION ALL` of the two (MG-REQ-0456.2).
///
/// # Errors
///
/// Fails with [`PortError::Refused`] when a type is not a DuckDB type, and with the error of
/// the database otherwise.
pub fn common_type(
    connection: &mut dyn DatabaseConnection,
    left: &str,
    right: &str,
) -> Result<String, PortError> {
    if left == right {
        return Ok(left.to_owned());
    }
    let not_a_type = |text: &str| PortError::Refused(format!("`{text}` is not a DuckDB type"));
    let left = sql_type(left).ok_or_else(|| not_a_type(left))?;
    let right = sql_type(right).ok_or_else(|| not_a_type(right))?;
    let sql = format!(
        // sql: identifiers quoted by quote_identifier; types checked by sql_type
        "SELECT typeof(c) FROM (SELECT CAST(NULL AS {left}) AS c \
         UNION ALL SELECT CAST(NULL AS {right}) AS c) LIMIT 1"
    );
    let batches = connection.query_arrow(&sql, &[])?;
    let batch = batches
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .ok_or_else(|| PortError::Failed("DuckDB gave no common type".to_owned()))?;
    let column = cast(batch.column(0), &DataType::Utf8)
        .map_err(|error| PortError::Failed(error.to_string()))?;
    let column = column.as_string::<i32>();
    if column.is_null(0) {
        return Err(PortError::Failed("DuckDB gave no common type".to_owned()));
    }
    Ok(column.value(0).to_owned())
}

/// Whether a Parquet column of type `file` is read into the raw type `raw` without loss
/// (MG-REQ-0456.3): the same type, an integer to a wider integer, `FLOAT` to `DOUBLE`, a
/// `DECIMAL` to one with no fewer integer and fraction digits, or `DATE` to `TIMESTAMP`.
#[must_use]
pub fn lossless(file: &str, raw: &str) -> bool {
    if file == raw {
        return true;
    }
    if let (Some(from), Some(to)) = (integer(file), integer(raw)) {
        return match (from, to) {
            ((false, small), (false, large)) | ((true, small), (true, large)) => small < large,
            ((true, small), (false, large)) => small < large,
            ((false, _), (true, _)) => false,
        };
    }
    if let (Some(from), Some(to)) = (decimal(file), decimal(raw)) {
        return to.0 - to.1 >= from.0 - from.1 && to.1 >= from.1;
    }
    matches!((file, raw), ("FLOAT", "DOUBLE") | ("DATE", "TIMESTAMP"))
}

/// Whether an integer type is unsigned, and its width in bytes.
fn integer(data_type: &str) -> Option<(bool, u8)> {
    Some(match data_type {
        "TINYINT" => (false, 1),
        "SMALLINT" => (false, 2),
        "INTEGER" => (false, 4),
        "BIGINT" => (false, 8),
        "HUGEINT" => (false, 16),
        "UTINYINT" => (true, 1),
        "USMALLINT" => (true, 2),
        "UINTEGER" => (true, 4),
        "UBIGINT" => (true, 8),
        "UHUGEINT" => (true, 16),
        _ => return None,
    })
}

/// The precision and scale of `DECIMAL(<p>,<s>)`.
fn decimal(data_type: &str) -> Option<(i64, i64)> {
    let arguments = data_type.strip_prefix("DECIMAL(")?.strip_suffix(')')?;
    let (precision, scale) = arguments.split_once(',')?;
    Some((precision.trim().parse().ok()?, scale.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::{lossless, sql_type};

    #[test]
    fn widenings_are_lossless() {
        assert!(lossless("INTEGER", "BIGINT"));
        assert!(lossless("UTINYINT", "SMALLINT"));
        assert!(!lossless("BIGINT", "INTEGER"));
        assert!(!lossless("INTEGER", "UBIGINT"));
        assert!(lossless("FLOAT", "DOUBLE"));
        assert!(lossless("DECIMAL(10,2)", "DECIMAL(12,3)"));
        assert!(!lossless("DECIMAL(10,2)", "DECIMAL(10,3)"));
        assert!(lossless("DATE", "TIMESTAMP"));
        assert!(!lossless("VARCHAR", "BIGINT"));
        assert!(!lossless("BIGINT", "VARCHAR"));
    }

    #[test]
    fn only_plain_types_reach_sql() {
        assert_eq!(sql_type("DECIMAL(18,3)"), Some("DECIMAL(18,3)"));
        assert_eq!(
            sql_type("STRUCT(\"a b\" INTEGER, c VARCHAR[])"),
            Some("STRUCT(\"a b\" INTEGER, c VARCHAR[])")
        );
        assert_eq!(sql_type("INTEGER); DROP TABLE x; --"), None);
        assert_eq!(sql_type("VARCHAR) FROM t ('"), None);
        assert_eq!(sql_type(""), None);
    }
}
