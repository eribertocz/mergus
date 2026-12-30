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
