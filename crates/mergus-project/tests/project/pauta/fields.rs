//! Tests of the rules between the fields of a declaration (MG-REQ-0600.4), beside the cases of Pauta
//! itself, each with the line where it is told.

use mergus_project::Rule;

use super::declared;

/// The rule and the line of what is wrong in `gold.a` with `fields`, which start at line 4.
#[cfg(test)]
fn wrong(fields: &str) -> Vec<(String, Option<usize>)> {
    let text = format!("pauta: 1\nname: gold.a\ncode: {{duckdb: a.sql}}\n{fields}\n");
    let (_, faults) = declared(&[
        ("code/models/a.model.yaml", &text),
        ("code/models/a.sql", "SELECT 1 AS id"),
    ]);
    let faults = faults.iter();
    faults.map(|it| (it.rule.to_string(), it.line)).collect()
}

/// `rule` at `line`.
fn at(rule: &str, line: usize) -> (String, Option<usize>) {
    (rule.to_owned(), Some(line))
}

/// MG-REQ-0600.4: the columns of `history` are its own, are times with a zone, and the end of the
/// row in force is empty.
// size: one table: each way a history can be wrong
#[test]
fn mg_req_0600_4_the_columns_of_history() {
    let columns = |since: &str, until: &str| {
        format!("columns:\n  id: int64\n  since: {since}\n  until: {until}\n")
    };
    let history =
        |from: &str, to: &str| format!("history: {{by: id, valid_from: {from}, valid_to: {to}}}");
    let time = "timestamptz";
    let required = "{type: timestamptz, required: true}";
    let good = columns(time, time) + &history("since", "until");
    assert_eq!(wrong(&good), []);
    let good = columns(required, time) + &history("since", "until");
    assert_eq!(wrong(&good), []);
    for (columns, history, faults) in [
        (
            columns(time, time),
            history("since", "since"),
            vec![at("T112", 8)],
        ),
        (
            columns(time, time),
            history("id", "until"),
            vec![at("T112", 5), at("T112", 8)],
        ),
        (
            columns(time, time),
            history("since", "id"),
            vec![at("T112", 5), at("T112", 8)],
        ),
        (
            columns("date", time),
            history("since", "until"),
            vec![at("T112", 6)],
        ),
        (
            columns(time, "timestamp"),
            history("since", "until"),
            vec![at("T112", 7)],
        ),
        (
            columns(time, required),
            history("since", "until"),
            vec![at("T112", 7)],
        ),
        (
            columns(time, time),
            history("since", "end"),
            vec![at("T103", 8)],
        ),
    ] {
        let mut found = wrong(&(columns.clone() + &history));
        found.sort_unstable();
        assert_eq!(found, faults, "{columns}{history}");
    }
}

/// MG-REQ-0600.4: a list, a structure and JSON identify no row, and what is required is declared.
#[test]
fn mg_req_0600_4_what_identifies_a_row_and_what_is_required() {
    for (data_type, faults) in [
        ("string", vec![]),
        ("json", vec![at("T113", 6)]),
        ("{list: int64}", vec![at("T113", 6)]),
    ] {
        let data_type = match data_type.starts_with('{') {
            true => format!("{{type: {data_type}}}"),
            false => data_type.to_owned(),
        };
        let fields = format!("columns:\n  id: int64\n  own: {data_type}\nkey: [own]");
        assert_eq!(wrong(&fields), faults, "{data_type}");
    }
    let requires = "columns: {id: int64}\nrequires: [org.example]";
    assert_eq!(wrong(requires), [at("T108", 5)]);
    let declared = format!("{requires}\nextensions: {{org.example: {{}}}}");
    assert_eq!(wrong(&declared), []);
    let other = format!("{requires}\nextensions: {{org.other: {{}}}}");
    assert_eq!(wrong(&other), [at("T108", 5)]);
}

/// MG-REQ-0600.4: tables that need each other are told, and so is what needs one of them; what they
/// need is not.
#[test]
fn mg_req_0600_4_a_loop_is_told_of_each_table_in_it() {
    let model = |name: &str, reads: &[&str]| {
        let inputs = reads.iter().map(|read| format!("{read}: gold.{read}"));
        let inputs: Vec<_> = inputs.collect();
        format!(
            "pauta: 1\nname: gold.{name}\ninputs: {{{}}}\ncode: {{duckdb: a.sql}}\n\
             columns: {{id: int64}}\n",
            inputs.join(", ")
        )
    };
    let models = [
        ("code/models/base.model.yaml", model("base", &[])),
        ("code/models/a.model.yaml", model("a", &["base", "c"])),
        ("code/models/b.model.yaml", model("b", &["a", "base"])),
        ("code/models/c.model.yaml", model("c", &["b"])),
        (
            "code/models/after.model.yaml",
            model("after", &["c", "base"]),
        ),
        ("code/models/apart.model.yaml", model("apart", &["base"])),
    ];
    let mut files: Vec<_> = models.iter().map(|(a, b)| (*a, b.as_str())).collect();
    files.push(("code/models/a.sql", "SELECT 1 AS id"));
    let (_, faults) = declared(&files);
    let mut told: Vec<_> = faults
        .iter()
        .map(|it| (it.path.as_str(), it.rule))
        .collect();
    told.sort_unstable();
    told.dedup();
    let expected = ["a", "after", "b", "c"].map(|name| format!("code/models/{name}.model.yaml"));
    assert_eq!(
        told,
        expected.each_ref().map(|path| (path.as_str(), Rule::T102))
    );
}

/// MG-REQ-0600.4: the code of Mergus that carries each rule.
#[test]
fn mg_req_0600_4_each_rule_has_its_code() {
    for (rules, code) in [
        (&[Rule::T001, Rule::T005][..], "MG-0658"),
        (&[Rule::T101, Rule::T113, Rule::T116], "MG-0659"),
        (&[Rule::T206, Rule::T207], "MG-0660"),
        (&[Rule::T201, Rule::T205, Rule::T211, Rule::T217], "MG-0661"),
    ] {
        for rule in rules {
            assert_eq!(rule.code(), code, "{rule}");
        }
    }
}

/// What is wrong in `gold.a` with `fields`, which start at line 5, that reads `raw.o`.
#[cfg(test)]
fn wrong_beside(input: &str, fields: &str) -> Vec<(String, Option<usize>)> {
    let text = format!(
        "pauta: 1\nname: gold.a\ncode: {{duckdb: a.sql}}\ninputs: {{o: {input}}}\n{fields}\n"
    );
    let (_, faults) = declared(&[
        ("code/models/a.model.yaml", &text),
        ("code/models/a.sql", "SELECT 1 AS id"),
        (
            "code/sources/o.model.yaml",
            "pauta: 1\nname: raw.o\nexternal: true\n\
             columns: {id: int64, small: int8, day: date, moment: timestamp, note: string}\n",
        ),
    ]);
    let faults = faults.iter();
    let mut faults: Vec<_> = faults.map(|it| (it.rule.to_string(), it.line)).collect();
    faults.sort_unstable();
    faults
}

/// MG-REQ-0600.4: a `reference` compares as many columns as there are, each with one of a type that
/// fits in the other, and the values of a check are of the type of its column.
#[test]
fn mg_req_0600_4_what_a_check_compares() {
    let columns = "columns: {id: int32, yes: boolean, code: uuid, tags: {type: {list: int8}}}\n";
    let reference = |ours: &str, table: &str, theirs: &str| {
        format!(
            "{{type: reference, columns: [{ours}], to: {{table: {table}, columns: [{theirs}]}}}}"
        )
    };
    for (check, faults) in [
        (reference("id", "raw.o", "id"), vec![]),
        (reference("id", "raw.o", "small"), vec![]),
        (reference("id", "raw.o", "note"), vec!["T111"]),
        (reference("id", "raw.o", "none"), vec!["T111"]),
        (reference("id, yes", "raw.o", "id"), vec!["T111"]),
        (reference("id", "raw.none", "id"), vec!["T111"]),
        (reference("none", "raw.o", "id"), vec!["T103"]),
        ("{type: range, column: id, min: 1}".to_owned(), vec![]),
        ("{type: range, column: id, min: a}".to_owned(), vec!["T113"]),
        (
            "{type: range, column: code, min: 1}".to_owned(),
            vec!["T113", "T113"],
        ),
        (
            "{type: allowed, column: yes, values: [true]}".to_owned(),
            vec![],
        ),
        (
            "{type: allowed, column: tags, values: [1]}".to_owned(),
            vec!["T113", "T113"],
        ),
    ] {
        let found = wrong_beside("raw.o", &format!("{columns}checks:\n  - {check}"));
        let expected: Vec<_> = faults.iter().map(|rule| at(rule, 7)).collect();
        assert_eq!(found, expected, "{check}");
    }
}

/// MG-REQ-0600.4: the parts of an input are those of the table, by columns of one type or, by a
/// time longer than an hour, by two of time.
#[test]
fn mg_req_0600_4_what_separates_the_parts() {
    let columns = "columns: {id: int64, day: date, moment: timestamp}\n";
    for (part, parts, rules) in [
        ("day", "{by: day}", vec![]),
        ("moment", "{by: day}", vec!["T106"]),
        ("moment", "{by: day, every: day}", vec![]),
        ("id", "{by: day, every: day}", vec!["T106"]),
        ("day", "{by: id, every: day}", vec!["T106", "T106"]),
        ("moment", "{by: moment, every: hour}", vec![]),
        ("day", "{by: day, every: hour}", vec!["T106"]),
        ("moment", "{by: day, every: hour}", vec!["T106"]),
        ("[day, id]", "{by: [day, id], every: day}", vec!["T106"]),
        ("[day, id]", "{by: day}", vec!["T105"]),
        ("none", "{by: day}", vec!["T104"]),
        ("day", "{by: none}", vec!["T103"]),
    ] {
        let input = format!("{{from: raw.o, part: {part}}}");
        let found = wrong_beside(&input, &format!("{columns}parts: {parts}"));
        let found: Vec<_> = found.iter().map(|(rule, _)| rule.as_str()).collect();
        assert_eq!(found, rules, "{part} {parts}");
    }
}

/// A value of another type is told as it was written.
#[test]
fn mg_req_0600_4_a_value_of_another_type_is_told_as_written() {
    for (value, told) in [("a", "`a`"), ("1.5", "`1.5`"), ("true", "`true`")] {
        let text = format!(
            "pauta: 1\nname: gold.a\ncode: {{duckdb: a.sql}}\ncolumns: {{id: int32}}\n\
             checks: [{{type: allowed, column: id, values: [{value}]}}]\n"
        );
        let (_, faults) = declared(&[
            ("code/models/a.model.yaml", &text),
            ("code/models/a.sql", "SELECT 1 AS id"),
        ]);
        let faults: Vec<String> = faults.iter().map(|it| it.detail.to_string()).collect();
        assert!(faults.len() == 1 && faults[0].contains(told), "{faults:?}");
    }
}
