//! The table of types against the types DuckDB describes.

use arrow::datatypes::{DataType, Field, TimeUnit};

use super::{duckdb_type, field, is_scalar, is_type};
use crate::{SqlText, is_column_type};

/// The type that DuckDB holds a field of `data_type` in.
fn held(data_type: DataType) -> Option<String> {
    let held = duckdb_type(&Field::new("c", data_type, true));
    held.as_ref().map(|held| SqlText::as_str(held).to_owned())
}

#[test]
fn mg_req_0604_a_type_is_the_one_of_its_field() {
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
        "UUID",
        "JSON",
        "INTEGER[]",
        "JSON[][]",
        "MAP(VARCHAR, TIMESTAMP WITH TIME ZONE)",
        "STRUCT(\"a\" DECIMAL(4,1), \"b \"\"c\"\", (d\" UUID[], \"año\" MAP(INTEGER, JSON))",
    ] {
        let found = field("c", name).unwrap_or_else(|| panic!("{name} has no field"));
        assert_eq!(found.name(), "c");
        assert_eq!(duckdb_type(&found).unwrap().as_str(), name);
    }
}

/// DuckDB quotes the names of a struct only when they need it.
#[test]
fn mg_req_0604_a_struct_is_one_type_quoted_or_not() {
    let bare = field("c", "STRUCT(id_1 INTEGER, año DATE, 😀 DATE)");
    let quoted = "STRUCT(\"id_1\" INTEGER, \"año\" DATE, \"😀\" DATE)";
    assert!(bare.is_some());
    assert_eq!(bare, field("c", quoted));
    assert!(bare.is_some());
}

#[test]
fn mg_req_0604_a_type_without_an_equivalent_has_no_field() {
    for name in [
        "HUGEINT",
        "UHUGEINT",
        "ENUM('a', 'it''s', 'x)]')",
        "\"NULL\"",
        "DECIMAL(4,1)[2]",
        "HUGEINT[]",
        "STRUCT(a INTERVAL)",
        "STRUCT(a)",
        "TUPLE(INTEGER, INTEGER)",
        "MAP(VARCHAR)",
        "MAP(BIT, INTEGER)",
        "UNION(a INTEGER)",
        "VARIANT",
        "INTERVAL",
        "BIT",
        "TIME WITH TIME ZONE",
        "DECIMAL(39,0)",
        "DECIMAL(2,3)",
        "DECIMAL(+1,0)",
        "A TYPE OF ANOTHER DUCKDB",
    ] {
        assert_eq!(field("c", name), None, "{name}");
    }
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
        assert_eq!(held(arrow).as_deref(), Some(name));
    }
    let list = |element| DataType::List(Field::new("item", element, true).into());
    for arrow in [
        zone(TimeUnit::Second),
        DataType::Time64(TimeUnit::Nanosecond),
        DataType::Decimal128(5, -1),
        DataType::Decimal128(3, 4),
        DataType::Decimal256(40, 0),
        DataType::Date64,
        DataType::Null,
        list(DataType::Null),
        DataType::Struct(vec![Field::new("a", DataType::Date64, true)].into()),
    ] {
        assert_eq!(held(arrow.clone()), None, "{arrow}");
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
