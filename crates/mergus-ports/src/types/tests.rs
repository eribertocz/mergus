//! The table of types against the types DuckDB describes.

use arrow::datatypes::{DataType, TimeUnit};

use super::{Carried, carried, change, duckdb_type, held, is_scalar, is_type, members};
use crate::{SqlText, is_column_type};

#[test]
fn mg_req_0604_1_a_type_carried_as_it_is_is_the_type_of_its_arrow_type() {
    for name in [
        "BOOLEAN",
        "TINYINT",
        "SMALLINT",
        "INTEGER",
        "BIGINT",
        "UTINYINT",
        "USMALLINT",
        "UINTEGER",
        "UBIGINT",
        "FLOAT",
        "DOUBLE",
        "DECIMAL(1,0)",
        "DECIMAL(18,3)",
        "DECIMAL(38,38)",
        "VARCHAR",
        "BLOB",
        "DATE",
        "TIME",
        "TIMESTAMP",
        "TIMESTAMP_S",
        "TIMESTAMP_MS",
        "TIMESTAMP_NS",
        "TIMESTAMP WITH TIME ZONE",
        "TIMESTAMPTZ_NS",
    ] {
        let Carried::Same(arrow) = carried(name) else {
            panic!("{name} is not carried as it is");
        };
        assert_eq!(
            duckdb_type(&arrow).as_ref().map(SqlText::as_str),
            Some(name),
            "{arrow}"
        );
        assert_eq!(held(name), Some((name, arrow)));
    }
}

#[test]
fn mg_req_0604_2_a_converted_type_is_held_in_a_type_carried_as_it_is() {
    let decimal = ("DECIMAL(38,0)", DataType::Decimal128(38, 0));
    let text = ("VARCHAR", DataType::Utf8);
    for (name, expected) in [
        ("HUGEINT", &decimal),
        ("UHUGEINT", &decimal),
        ("UUID", &text),
        ("JSON", &text),
        ("ENUM('a', 'it''s', 'x)]')", &text),
        ("\"NULL\"", &("INTEGER", DataType::Int32)),
    ] {
        assert_eq!(held(name).as_ref(), Some(expected), "{name}");
    }
}

#[test]
fn mg_req_0604_3_every_other_type_is_refused_with_a_change() {
    let text = "`CAST(tags AS VARCHAR) AS tags` to keep it as text";
    let whole = "`to_json(tags) AS tags` to keep it whole, as text";
    let list = "`to_json(tags) AS tags` to keep it whole, as text, or \
                `unnest(tags) AS tags` for one row per element";
    for (name, expected) in [
        ("INTEGER[]", list),
        ("DECIMAL(4,1)[2]", list),
        ("STRUCT(a INTEGER)[]", list),
        ("STRUCT(a INTEGER)", whole),
        ("TUPLE(INTEGER, INTEGER)", whole),
        ("MAP(VARCHAR, INTEGER)", whole),
        ("UNION(a INTEGER)", whole),
        ("VARIANT", whole),
        ("INTERVAL", text),
        ("BIT", text),
        ("BIGNUM", text),
        ("GEOMETRY", text),
        ("TIME WITH TIME ZONE", text),
        ("TIME_NS", text),
        ("TYPE", text),
        ("DECIMAL(39,0)", text),
        ("DECIMAL(2,3)", text),
        ("DECIMAL(+1,0)", text),
        ("A TYPE OF ANOTHER DUCKDB", text),
    ] {
        assert_eq!(held(name), None, "{name}");
        assert_eq!(
            change("tags", name)
                .text::<mergus_contracts::Text, mergus_contracts::Value>()
                .to_string(),
            expected,
            "{name}"
        );
    }
    for name in ["Tags", "2tags", "my tags", "", "año"] {
        let quoted = format!("`CAST(\"{name}\" AS VARCHAR) AS \"{name}\"` to keep it as text");
        assert_eq!(
            change(name, "BIT")
                .text::<mergus_contracts::Text, mergus_contracts::Value>()
                .to_string(),
            quoted
        );
    }
    assert!(
        change("_tags_2", "BIT")
            .text::<mergus_contracts::Text, mergus_contracts::Value>()
            .to_string()
            .contains("CAST(_tags_2 AS")
    );
}

#[test]
fn mg_req_0604_an_arrow_type_without_an_exact_duckdb_type_has_none() {
    let zone = |unit| DataType::Timestamp(unit, Some("America/Lima".into()));
    for (arrow, name) in [
        (DataType::LargeUtf8, "VARCHAR"),
        (DataType::Utf8View, "VARCHAR"),
        (DataType::LargeBinary, "BLOB"),
        (DataType::BinaryView, "BLOB"),
        (zone(TimeUnit::Microsecond), "TIMESTAMP WITH TIME ZONE"),
        (zone(TimeUnit::Nanosecond), "TIMESTAMPTZ_NS"),
    ] {
        assert_eq!(
            duckdb_type(&arrow).as_ref().map(SqlText::as_str),
            Some(name)
        );
    }
    for arrow in [
        zone(TimeUnit::Second),
        DataType::Time64(TimeUnit::Nanosecond),
        DataType::Decimal128(5, -1),
        DataType::Decimal128(3, 4),
        DataType::Decimal256(40, 0),
        DataType::Date64,
        DataType::Null,
    ] {
        assert_eq!(duckdb_type(&arrow), None, "{arrow}");
    }
}

/// What DuckDB describes is written back in a statement; any other text is not.
#[test]
fn mg_req_0007_only_a_type_duckdb_describes_is_written_in_a_statement() {
    for name in [
        "INTEGER",
        "STRUCT(\"a b\" INTEGER, \"x\"\"y\" INTEGER, \"c,(\" INTEGER[])",
        "UNION(\"a \"\"b\" INTEGER)",
        "ENUM('a', 'it''s', 'x)]')",
        "MAP(INTEGER, \"NULL\"[])",
        "TIME WITH TIME ZONE[]",
        "STRUCT(a DECIMAL(4,1))[2]",
        "TUPLE(INTEGER, VARCHAR)",
    ] {
        assert!(is_type(name), "{name}");
    }
    for name in [
        "",
        "integer",
        "INTEGER); DROP TABLE t; --",
        "INTEGER[x]",
        "STRUCT(a) INTEGER)",
        "STRUCT(\"a\"b\" INTEGER)",
        "STRUCT(a DROP)",
        "ENUM('a' DEFAULT 'b')",
        "ENUM(a)",
    ] {
        assert!(!is_type(name), "{name}");
    }
    assert!(is_column_type("HUGEINT") && is_scalar("DECIMAL(4,1)"));
    assert!(!is_column_type("\"NULL\"") && !is_scalar("INTEGER[]") && !is_scalar("ENUM('a')"));
}

#[test]
fn mg_req_0634_the_members_of_a_nested_type_are_its_inner_types() {
    assert_eq!(members("BIGINT[]"), Some(vec!["BIGINT"]));
    assert_eq!(members("BIGINT[3][]"), Some(vec!["BIGINT[3]"]));
    assert_eq!(members("MAP(DATE, BIT[])"), Some(vec!["DATE", "BIT[]"]));
    let nested = "STRUCT(\"a, b\" DECIMAL(4,1), c TIME WITH TIME ZONE)";
    assert_eq!(
        members(nested),
        Some(vec!["DECIMAL(4,1)", "TIME WITH TIME ZONE"])
    );
    assert_eq!(members("DECIMAL(4,1)"), None);
    assert_eq!(members("STRUCT(a)"), None);
}
