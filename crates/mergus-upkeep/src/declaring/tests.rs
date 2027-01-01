//! Tests of the drafts: what a declaration says, and the lines of one that exists that change.

use mergus_load::KnownTable;
use mergus_ports::ResultColumn;
use mergus_project::read_declaration;

use super::draft::Draft;

/// Columns of the database, each `<name>: <type>`.
fn columns(written: &[&str]) -> Vec<ResultColumn> {
    let column = |it: &&str| {
        let (name, data_type) = it.split_once(": ").unwrap();
        ResultColumn {
            name: name.to_owned(),
            data_type: data_type.to_owned(),
        }
    };
    written.iter().map(column).collect()
}

/// The draft of the loaded table `raw.orders` with the columns `written`.
fn loaded(written: &[&str]) -> Draft {
    let known = KnownTable {
        name: "raw.orders".to_owned(),
        columns: columns(written),
        ..KnownTable::default()
    };
    let (draft, left) = Draft::loaded(&known);
    assert!(left.is_empty(), "{left:?}");
    draft
}

/// What `draft` makes of the declaration `text`, whose lines are `<line>-<before>+<after>`.
fn amended(draft: &Draft, text: &str) -> (String, Vec<String>, Vec<String>) {
    let current = read_declaration("code/sources/orders.model.yaml", text).unwrap();
    let amended = draft.amended(&current, text).unwrap();
    let lines = amended.lines.iter().map(|it| {
        let before = it.before.as_deref().unwrap_or("nothing");
        format!("{}-{before}+{}", it.line, it.after)
    });
    let left = amended.left.iter().map(ToString::to_string).collect();
    (amended.text, lines.collect(), left)
}

/// MG-REQ-0609.4, MG-REQ-0609.7: the columns, their types, the key and which are of persons, each
/// with a name that Pauta takes.
#[test]
fn mg_req_0609_4_a_loaded_table_says_all_that_is_known() {
    let known = KnownTable {
        name: "raw.orders".to_owned(),
        columns: columns(&[
            "ID: BIGINT",
            "Order Date: DATE",
            "order_date: VARCHAR",
            "amount: DECIMAL(18,2)",
            "tags: VARCHAR[]",
            "odd: BIGNUM",
        ]),
        key: vec!["id".to_owned()],
        personal: vec!["Order_Date".to_owned()],
    };
    let (draft, left) = Draft::loaded(&known);
    let text = draft.text();
    let declared = read_declaration("code/sources/orders.model.yaml", &text).unwrap();
    assert!(declared.external, "{text}");
    assert!(text.contains("key: [ID]\n"), "{text}");
    assert!(text.contains("description: \"Order Date\"}\n"), "{text}");
    assert!(text.contains("personal_data: true"), "{text}");
    assert_eq!(declared.columns.len(), 5, "{text}");
    let [left] = &left[..] else {
        panic!("{left:?}")
    };
    assert!(left.to_string().contains("BIGNUM"), "{left}");
}

/// MG-REQ-0609.6: a key that lacks a column identifies nothing, so it is not written.
#[test]
fn mg_req_0609_6_a_key_that_is_not_whole_is_left_out() {
    let known = KnownTable {
        name: "raw.orders".to_owned(),
        columns: columns(&["id: BIGINT"]),
        key: vec!["id".to_owned(), "line".to_owned()],
        ..KnownTable::default()
    };
    let (draft, _) = Draft::loaded(&known);
    assert_eq!(draft.key, [] as [String; 0]);
    assert!(!draft.text().contains("key"));
}

/// MG-REQ-0609.1, MG-REQ-0609.2: a model names its code and what it reads, and one in between is not
/// stored; a column that Pauta does not take is left out and said.
#[test]
fn mg_req_0609_1_a_model_says_its_code_its_inputs_and_its_columns() {
    let mut draft = Draft {
        name: "intermediate.clean".to_owned(),
        code: Some("clean.sql".to_owned()),
        computed: true,
        inputs: vec![("o".to_owned(), "raw.orders".to_owned())],
        ..Draft::default()
    };
    let left = draft.giving(&columns(&[
        "id: BIGINT",
        "ID: BIGINT",
        "a b: DATE",
        "span: INTERVAL",
    ]));
    assert_eq!(
        draft.text(),
        "pauta: 1\nname: intermediate.clean\ncode: {duckdb: clean.sql}\nstored: false\n\
         inputs:\n  o: raw.orders\ncolumns:\n  id: int64\n"
    );
    let left: Vec<String> = left.iter().map(ToString::to_string).collect();
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(
        left[0].contains("`ID`") && left[1].contains("`a b`"),
        "{left:?}"
    );
    assert!(left[2].contains("INTERVAL"), "{left:?}");
}

/// A declaration that a person wrote, with their comments and the extension of another tool.
const WRITTEN: &str = "# Ours\npauta: 1\nname: raw.orders\nexternal: true\n\
                       columns:\n  # the number of the order\n  id: int32  # short\n  \
                       note:\n    type: string\n    description: |\n      what\n      they said\n\
                       extensions: {other: {color: red}}\n";

/// MG-REQ-0609.5: a new column is a new line and a type that grew changes in its place; comments,
/// order and the extensions of others stay.
#[test]
fn mg_req_0609_5_only_the_lines_that_change_are_written() {
    let draft = loaded(&["id: BIGINT", "note: VARCHAR", "paid: BOOLEAN"]);
    let (text, lines, left) = amended(&draft, WRITTEN);
    assert_eq!(left, [] as [String; 0]);
    assert_eq!(
        lines,
        [
            "7-  id: int32  # short+  id: int64  # short",
            "13-nothing+  paid: boolean"
        ]
    );
    let expected = WRITTEN
        .replace("id: int32", "id: int64")
        .replace("extensions", "  paid: boolean\nextensions");
    assert_eq!(text, expected);
    // What it says already changes nothing.
    assert_eq!(amended(&draft, &text), (text.clone(), vec![], vec![]));
}

/// MG-REQ-0609.5: a line that other lines repeat is told as what it was, beside lines that are new.
#[test]
fn mg_req_0609_5_lines_that_repeat_are_told_each_by_itself() {
    let draft = loaded(&[
        "id: BIGINT",
        "units: INTEGER",
        "price: DECIMAL(12,2)",
        "paid: BOOLEAN",
    ]);
    let long = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns:\n  id:\n    type: int32\n  \
                units:\n    type: int32\n  price: \"decimal(10,2)\"\n";
    let (text, lines, _) = amended(&draft, long);
    assert_eq!(
        lines,
        [
            "6-    type: int32+    type: int64",
            "9-  price: \"decimal(10,2)\"+  price: \"decimal(12,2)\"",
            "10-nothing+  paid: boolean"
        ],
        "{text}"
    );
}

/// MG-REQ-0609.5: columns on one line stay on it, and CRLF stays CRLF.
#[test]
fn mg_req_0609_5_the_form_of_the_file_stays() {
    let draft = loaded(&["id: BIGINT", "paid: BOOLEAN"]);
    let short = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n";
    let (text, lines, _) = amended(&draft, short);
    assert!(
        text.ends_with("columns: {id: int64, paid: boolean}\n"),
        "{text}"
    );
    assert_eq!(lines.len(), 1);
    let windows = "pauta: 1\r\nname: raw.orders\r\nexternal: true\r\ncolumns:\r\n  id: int64";
    let (text, lines, _) = amended(&draft, windows);
    assert!(
        text.ends_with("  id: int64\r\n  paid: boolean\r\n"),
        "{text:?}"
    );
    assert_eq!(lines, ["6-nothing+  paid: boolean"]);
}

/// MG-REQ-0609.5: a name that the code reads now is a new input, also where there were none.
#[test]
fn mg_req_0609_5_a_new_input_is_added() {
    let draft = Draft {
        name: "gold.sold".to_owned(),
        code: Some("sold.sql".to_owned()),
        inputs: vec![("o".to_owned(), "raw.orders".to_owned())],
        ..Draft::default()
    };
    let text = "pauta: 1\nname: gold.sold\ncode: {duckdb: sold.sql}\ncolumns:\n  id: int64\n";
    let current = read_declaration("code/models/gold/sold.model.yaml", text).unwrap();
    let amended = draft.amended(&current, text).unwrap();
    assert!(
        amended.text.contains("inputs:\n  o: raw.orders\ncolumns:"),
        "{}",
        amended.text
    );
    let lines: Vec<usize> = amended.lines.iter().map(|it| it.line).collect();
    assert_eq!(lines, [4, 5]);
}

/// MG-REQ-0609.5, MG-REQ-0609.6: a column that is gone and one of persons are said, not changed.
#[test]
fn mg_req_0609_6_what_a_person_decides_is_said() {
    let known = KnownTable {
        name: "raw.orders".to_owned(),
        columns: columns(&["id: BIGINT"]),
        personal: vec!["id".to_owned()],
        ..KnownTable::default()
    };
    let text = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns:\n  id: int64\n  old: date\n";
    let (same, lines, left) = amended(&Draft::loaded(&known).0, text);
    assert_eq!((same.as_str(), lines.len()), (text, 0));
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].contains("personal_data"), "{left:?}");
    assert!(
        left[1].contains("`old`") && left[1].contains("line 6"),
        "{left:?}"
    );
}
