//! Tests of what is said of a declaration that the schema of Pauta refuses (MG-REQ-0600.4): the
//! line, the field and what was meant.

use super::declared;

/// The line and the text of each problem of a declaration with `fields`, which start at line 4.
#[cfg(test)]
fn said(fields: &str) -> Vec<(usize, String)> {
    let text = format!("pauta: 1\nname: gold.a\ncode: {{duckdb: a.sql}}\n{fields}\n");
    let (_, faults) = declared(&[
        ("code/models/a.model.yaml", &text),
        ("code/models/a.sql", "SELECT 1 AS id"),
    ]);
    let said = faults.iter().map(|fault| {
        assert_eq!(fault.rule.to_string(), "T002", "{fields}");
        (fault.line.unwrap(), fault.detail.to_string())
    });
    said.collect()
}

/// MG-REQ-0600.4: each problem has its line, its field and the closest one there is.
// size: one table: what is said of each declaration
#[test]
fn mg_req_0600_4_a_declaration_is_told_what_the_schema_does_not_allow() {
    let id = "columns:\n  id: int64\n";
    let alone = [
        (
            "description: one",
            vec![(1, "the field `columns` is missing")],
        ),
        (
            "columns:\n  id: {typ: int64}",
            vec![
                (5, "`columns.id` has no `type`, which it needs"),
                (
                    5,
                    "there is no field `columns.id.typ`; did you mean `type`?",
                ),
            ],
        ),
        (
            "columns:\n  id: {type: int64, requird: true}",
            vec![(
                5,
                "there is no field `columns.id.requird`; did you mean `required`?",
            )],
        ),
        (
            "columns:\n  id: int63",
            vec![(5, "`columns.id` cannot be `int63`")],
        ),
        ("columns:\n  id: 3", vec![(5, "`columns.id` cannot be `3`")]),
        (
            "columns:\n  id: {type: int64, required: 3}",
            vec![(
                5,
                "`columns.id.required` is not valid: 3 is not of type \"boolean\"",
            )],
        ),
        (
            "columns:\n  id: {type: {list: int63}}",
            vec![(5, "`columns.id.type.list` cannot be `int63`")],
        ),
        // The type of a column alone, and not a column without its type.
        (
            "columns:\n  id: {struct: {a: int63}}",
            vec![(5, "`columns.id.struct.a` cannot be `int63`")],
        ),
    ];
    let after_columns = [
        (
            "owners: ana",
            vec![(6, "there is no field `owners`; did you mean `owner`?")],
        ),
        ("zzz: 1", vec![(6, "there is no field `zzz`")]),
        (
            "stored: false\nhistory: {by: id, valid_from: a, valid_to: b}",
            vec![(
                7,
                "`history` cannot be here with the other fields of the declaration",
            )],
        ),
        (
            "checks:\n- {type: range, column: id}",
            vec![(7, "`checks[0]` has no `min`, which it needs")],
        ),
        (
            "checks:\n- {type: range, colum: id, min: 1}",
            vec![
                (7, "`checks[0]` has no `column`, which it needs"),
                (
                    7,
                    "there is no field `checks[0].colum`; did you mean `column`?",
                ),
            ],
        ),
        (
            "checks:\n- {type: query, name: a}",
            vec![(7, "`checks[0]` has no `code`, which it needs")],
        ),
        (
            "checks:\n- {type: other, column: id}",
            vec![(
                7,
                "`checks[0]` cannot be `{\"column\":\"id\",\"type\":\"other\"}`",
            )],
        ),
        (
            "checks:\n- {severity: warn}",
            vec![(7, "`checks[0]` has no `type`, which it needs")],
        ),
        (
            "checks:\n- {column: id}",
            vec![(7, "`checks[0]` has no `type`, which it needs")],
        ),
        ("checks:\n- 3", vec![(7, "`checks[0]` cannot be `3`")]),
    ];
    let after_columns = after_columns.map(|(fields, told)| (format!("{id}{fields}"), told));
    let alone = alone.map(|(fields, told)| (fields.to_owned(), told));
    for (fields, told) in alone.into_iter().chain(after_columns) {
        let found = said(&fields);
        let found: Vec<_> = found
            .iter()
            .map(|(line, it)| (*line, it.as_str()))
            .collect();
        assert_eq!(found, told, "{fields}");
    }
}
