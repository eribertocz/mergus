//! The types of Pauta: the values of each, and which one fits in which.

use super::DataType;
use crate::pauta::yaml::read;

fn data_type(text: &str) -> DataType {
    DataType::read(&read(text.as_bytes()).unwrap()).unwrap()
}

#[test]
fn mg_req_0604_4_two_types_are_one_only_when_each_part_is() {
    let all = [
        "string",
        "date",
        "int32",
        "int64",
        "float32",
        "float64",
        "\"decimal(9,2)\"",
        "\"decimal(9,3)\"",
        "\"decimal(8,2)\"",
        "{list: int32}",
        "{list: int64}",
        "{map: {key: string, value: int32}}",
        "{map: {key: string, value: int64}}",
        "{map: {key: date, value: int32}}",
        "{struct: {a: int32}}",
        "{struct: {a: int64}}",
        "{struct: {b: int32}}",
        "{struct: {a: int32, b: date}}",
    ];
    for (at, one) in all.iter().enumerate() {
        for (of, other) in all.iter().enumerate() {
            assert_eq!(
                data_type(one) == data_type(other),
                at == of,
                "{one} {other}"
            );
        }
    }
    // The order of the fields does not count.
    let turned = data_type("{struct: {b: date, a: int32}}");
    assert_eq!(turned, data_type("{struct: {a: int32, b: date}}"));
}

fn holds(of: &str, value: &str) -> bool {
    data_type(of).holds(&read(value.as_bytes()).unwrap())
}

#[test]
fn mg_req_0600_4_a_written_value_is_of_its_type() {
    let good = [
        ("boolean", "true"),
        ("int8", "-128"),
        ("int64", "9223372036854775807"),
        ("int32", "1.0"),
        ("int32", "1e3"),
        ("int8", "0"),
        ("decimal(4,2)", "5e-1"),
        ("decimal(9,8)", "15e-7"),
        ("decimal(38,0)", "1e10"),
        ("float32", "0.5"),
        ("float64", "\"NaN\""),
        ("decimal(18,2)", "\"10.50\""),
        ("decimal(18,2)", "10"),
        ("decimal(10,8)", "0.00000010"),
        ("decimal(38,0)", "12345678901234567890123456789012345678"),
        ("decimal(2,2)", "\"0.25\""),
        ("string", "\"\""),
        ("binary", "\"00fF\""),
        ("date", "2024-02-29"),
        ("time", "\"13:45:00.123456\""),
        ("timestamp", "\"2026-01-31T13:45:00\""),
        ("timestamptz", "\"2026-01-31T13:45:00Z\""),
        ("timestamptz", "\"2026-01-31T13:45:00.5-05:30\""),
        ("uuid", "\"6f1c1f5e-0000-4000-8000-0123456789ab\""),
        ("json", "[1, {a: b}]"),
        ("{list: int8}", "[1, null]"),
        ("{struct: {a: int8, b: string}}", "{b: x}"),
        ("{map: {key: int32, value: string}}", "{\"1\": a}"),
        ("{map: {key: date, value: string}}", "{\"2026-01-01\": a}"),
        ("{map: {key: boolean, value: string}}", "{\"true\": a}"),
        ("{map: {key: string, value: string}}", "{\"1\": a}"),
        ("int8", "null"),
    ];
    for (of, value) in good {
        assert!(holds(of, value), "{value} is a {of}");
    }
    // An exponent of 1,000 is read, and no larger one.
    let one = |zeros: usize| format!("0.{}1e{}", "0".repeat(zeros - 1), zeros);
    assert!(holds("int8", &one(1000)));
    assert!(!holds("int8", &one(1001)));
}

#[test]
fn mg_req_0600_4_a_written_value_of_another_type_is_told() {
    let bad = [
        ("boolean", "\"true\""),
        ("int8", "128"),
        ("int8", "-129"),
        ("int64", "9223372036854775808"),
        ("int64", "1.7"),
        ("int64", "\"5\""),
        ("float64", "\"1\""),
        ("decimal(18,2)", "\"10.555\""),
        ("decimal(18,2)", "1.5"),
        ("decimal(4,2)", "100"),
        ("decimal(4,2)", "\"1e1\""),
        ("decimal(4,2)", "1e2000"),
        ("decimal(4,2)", "\"\""),
        ("string", "1"),
        ("binary", "\"0\""),
        ("binary", "\"0g\""),
        ("date", "2026-02-29"),
        ("date", "0000-01-01"),
        ("date", "2026-1-01"),
        ("date", "january"),
        ("time", "\"13:45\""),
        ("time", "\"13:60:00\""),
        ("time", "\"13:45:60\""),
        ("time", "\"24:00:00\""),
        ("time", "\"13:45:00.\""),
        ("time", "\"13:45:00.1234567\""),
        ("timestamp", "\"2026-01-31 13:45:00\""),
        ("timestamp", "\"2026-01-31T\""),
        ("timestamp", "\"2026-02-31T13:45:00\""),
        ("timestamp", "\"2026-01-31T25:45:00\""),
        ("timestamptz", "\"2026-01-31T13:45:00\""),
        ("timestamptz", "\"2026-01-31T13:45:00+24:00\""),
        ("timestamptz", "\"Z\""),
        ("timestamptz", "\"ñ\""),
        ("uuid", "\"6f1c\""),
        ("{list: int8}", "1"),
        ("{list: int8}", "[a]"),
        ("{struct: {a: int8}}", "{b: 1}"),
        ("{struct: {a: int8}}", "[1]"),
        ("{map: {key: int32, value: string}}", "{\"a\": a}"),
        ("{map: {key: int32, value: string}}", "[a]"),
    ];
    for (of, value) in bad {
        assert!(!holds(of, value), "{value} is no {of}");
    }
}

#[test]
fn mg_req_0604_4_a_type_fits_in_a_wider_one_only() {
    let fits = |from: &str, to: &str| data_type(from).fits(&data_type(to));
    let one = "{struct: {a: int8, b: string}}";
    let map = "{map: {key: int8, value: string}}";
    for (from, to) in [
        ("int8", "int8"),
        ("int8", "int64"),
        ("float32", "float64"),
        ("decimal(10,2)", "decimal(18,2)"),
        ("decimal(10,2)", "decimal(12,4)"),
        ("{list: int8}", "{list: int8}"),
        (one, "{struct: {b: string, a: int8}}"),
        (map, map),
    ] {
        assert!(fits(from, to), "{from} fits in {to}");
    }
    for (from, to) in [
        ("int64", "int32"),
        ("float64", "float32"),
        ("decimal(10,2)", "decimal(10,4)"),
        ("decimal(10,2)", "decimal(18,1)"),
        ("int8", "float64"),
        ("int32", "decimal(18,0)"),
        ("date", "timestamp"),
        ("string", "json"),
        ("{list: int8}", "{list: int16}"),
        (one, "{struct: {a: int8}}"),
        (one, "{struct: {a: int8, c: string}}"),
        (map, "{map: {key: int8, value: date}}"),
        (map, "{map: {key: int16, value: string}}"),
    ] {
        assert!(!fits(from, to), "{from} does not fit in {to}");
    }
}

#[test]
fn mg_req_0600_a_type_is_told_as_it_is_written() {
    let written = [
        "boolean",
        "int16",
        "float32",
        "decimal(18,2)",
        "string",
        "binary",
        "date",
        "time",
        "timestamp",
        "timestamptz",
        "uuid",
        "json",
        "{list: \"decimal(4,2)\"}",
        "{struct: {a: int8, b: {list: string}}}",
        "{map: {key: string, value: int64}}",
    ];
    for text in written {
        assert_eq!(data_type(text).to_string(), text);
    }
}
