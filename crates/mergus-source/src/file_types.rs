//! The raw types of the columns of a file table (MG-REQ-0456).

use mergus_ports::{SqlText, sql};

/// `data_type` when it can be written into SQL as a DuckDB type: outside double-quoted field
/// names, where `""` is a quote, it holds only ASCII letters, digits, `_`, spaces, `,`, `[`,
/// `]` and parentheses that never close more than they opened and balance at the end, so it
/// cannot end the `CAST` it is written in. `None` otherwise (MG-REQ-0007).
#[must_use]
pub fn sql_type(data_type: &str) -> Option<SqlText> {
    let mut depth = 0_u32;
    let mut quoted = false;
    let mut characters = data_type.chars().peekable();
    while let Some(character) = characters.next() {
        if quoted {
            match (character, characters.peek()) {
                ('"', Some('"')) => {
                    characters.next();
                }
                ('"', _) => quoted = false,
                ('\0' | '\n' | '\r', _) => return None,
                _ => {}
            }
            continue;
        }
        match character {
            '"' => quoted = true,
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1)?,
            ' ' | ',' | '[' | ']' | '_' => {}
            other if other.is_ascii_alphanumeric() => {}
            _ => return None,
        }
    }
    let usable = depth == 0 && !quoted && data_type.starts_with(|c: char| c.is_ascii_alphabetic());
    usable.then(|| SqlText::external(data_type))
}

/// The narrowest type that both `left` and `right` reach by the lossless widenings of
/// MG-REQ-0456.3, else `VARCHAR`, which every type reaches without loss (MG-REQ-0456.2).
#[must_use]
pub fn common_type(left: &str, right: &str) -> String {
    if lossless(left, right) {
        return right.to_owned();
    }
    if lossless(right, left) {
        return left.to_owned();
    }
    if let (Some(left), Some(right)) = (integer(left), integer(right)) {
        // One signed and one unsigned: the narrowest signed type wider than both.
        let width = left.1.max(right.1);
        let signed = [
            ("SMALLINT", 2),
            ("INTEGER", 4),
            ("BIGINT", 8),
            ("HUGEINT", 16),
        ];
        if let Some((name, _)) = signed.iter().find(|(_, bytes)| *bytes > width) {
            return (*name).to_owned();
        }
    }
    if let (Some(left), Some(right)) = (decimal(left), decimal(right)) {
        let scale = left.1.max(right.1);
        let precision = (left.0 - left.1).max(right.0 - right.1) + scale;
        if precision <= 38 {
            return format!("DECIMAL({precision},{scale})");
        }
    }
    "VARCHAR".to_owned()
}

/// A type every value of `data_type` reaches without loss and that keeps what a cast to
/// `data_type` drops, so that comparing a value cast to `data_type` and back with the value
/// cast to it tells a lossy cast (MG-REQ-0454); `None` when no such check applies.
#[must_use]
pub fn witness(data_type: &str) -> Option<SqlText> {
    if integer(data_type).is_some_and(|(_, bytes)| bytes < 16) {
        return Some(sql!("DECIMAL(38,10)"));
    }
    if decimal(data_type).is_some() {
        return Some(sql!("DOUBLE"));
    }
    match data_type {
        "FLOAT" => Some(sql!("DOUBLE")),
        "DATE" => Some(sql!("TIMESTAMP")),
        "TIMESTAMP" | "TIMESTAMP_S" | "TIMESTAMP_MS" => Some(sql!("TIMESTAMP_NS")),
        _ => None,
    }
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
    use super::{common_type, lossless, sql_type, witness};

    /// The type written for `data_type`, as text.
    fn written(data_type: &str) -> Option<String> {
        sql_type(data_type).map(String::from)
    }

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
        assert_eq!(written("DECIMAL(18,3)"), Some("DECIMAL(18,3)".to_owned()));
        assert_eq!(
            written("STRUCT(\"a b\" INTEGER, c VARCHAR[])"),
            Some("STRUCT(\"a b\" INTEGER, c VARCHAR[])".to_owned())
        );
        assert_eq!(
            written("STRUCT(\"a\"\"b\" INTEGER)"),
            Some("STRUCT(\"a\"\"b\" INTEGER)".to_owned())
        );
        assert_eq!(written("INTEGER); DROP TABLE x; --"), None);
        let payload = "STRUCT(\"(\" INTEGER)) AS a, 42 AS b, TRY_CAST(1 AS STRUCT(\")\" INTEGER)";
        assert_eq!(written(payload), None);
        assert_eq!(
            written("INTEGER) AS a, (SELECT 1) AS b, CAST(1 AS INTEGER"),
            None
        );
        assert_eq!(written("STRUCT(\"a)"), None);
        assert_eq!(written("VARCHAR) FROM t ('"), None);
        assert_eq!(written(""), None);
    }

    #[test]
    fn common_types_widen_without_loss() {
        assert_eq!(common_type("INTEGER", "BIGINT"), "BIGINT");
        assert_eq!(common_type("UINTEGER", "INTEGER"), "BIGINT");
        assert_eq!(common_type("FLOAT", "DOUBLE"), "DOUBLE");
        assert_eq!(
            common_type("DECIMAL(10,2)", "DECIMAL(5,4)"),
            "DECIMAL(12,4)"
        );
        assert_eq!(common_type("DATE", "TIMESTAMP"), "TIMESTAMP");
        assert_eq!(common_type("BIGINT", "DOUBLE"), "VARCHAR");
        assert_eq!(common_type("BOOLEAN", "BIGINT"), "VARCHAR");
    }

    #[test]
    fn a_witness_keeps_what_a_cast_drops() {
        for (data_type, kept) in [
            ("BIGINT", Some("DECIMAL(38,10)")),
            ("HUGEINT", None),
            ("DECIMAL(10,2)", Some("DOUBLE")),
            ("FLOAT", Some("DOUBLE")),
            ("DATE", Some("TIMESTAMP")),
            ("TIMESTAMP", Some("TIMESTAMP_NS")),
            ("TIMESTAMP_S", Some("TIMESTAMP_NS")),
            ("VARCHAR", None),
        ] {
            let written = witness(data_type).map(String::from);
            assert_eq!(written.as_deref(), kept, "{data_type}");
        }
    }
}
