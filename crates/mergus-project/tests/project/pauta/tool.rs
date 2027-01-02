//! Tests of what a declaration asks for that Mergus does not give, and of the external tables it
//! names (MG-REQ-0600, MG-REQ-0604).

use mergus_ports::ResultColumn;
use mergus_project::{Declaration, Fault};

use super::declared;

/// The declaration of `gold.report` with `fields`, over the external table `raw.orders`.
#[cfg(test)]
fn report(fields: &str) -> Declaration {
    let model = format!(
        "pauta: 1\nname: gold.report\ninputs: {{orders: raw.orders}}\n\
         columns: {{id: int64, day: timestamptz, until: timestamptz}}\n{fields}\n"
    );
    one(&model)
}

/// The declaration `text` in a project that has the external table `raw.orders`.
#[cfg(test)]
fn one(text: &str) -> Declaration {
    let orders = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n";
    let (declarations, faults) = declared(&[
        ("code/sources/orders.model.yaml", orders),
        ("code/models/report.model.yaml", text),
        ("code/models/report.sql", "SELECT * FROM orders"),
        (
            "code/models/report.py",
            "def report(orders): return orders\n",
        ),
        ("code/models/lib.py", "A = 1\n"),
    ]);
    assert_eq!(faults, [], "{text}");
    let mut found = declarations.into_iter();
    found
        .find(|it| it.name != "raw.orders")
        .expect("it is declared")
}

/// The rule, the line and the text of each of `faults`.
#[cfg(test)]
fn told(faults: Vec<Fault>) -> Vec<(String, Option<usize>, String)> {
    let told = faults.into_iter();
    told.map(|it| (it.rule.to_string(), it.line, it.detail.to_string()))
        .collect()
}

/// What Pauta has and Mergus does not run yet is `T214`, at its line, with its name.
#[test]
fn mg_req_0600_what_does_not_run_yet_says_so() {
    let sql = "code: {duckdb: report.sql}";
    assert_eq!(report(sql).unsupported(), []);
    for (fields, named) in [
        ("parts: {by: id}", "parts"),
        (
            "history: {by: id, valid_from: day, valid_to: until}",
            "history",
        ),
    ] {
        let asked = told(report(&format!("{sql}\n{fields}")).unsupported());
        let [(rule, line, text)] = asked.as_slice() else {
            panic!("{fields}: {asked:?}");
        };
        assert_eq!((rule.as_str(), *line), ("T214", Some(6)), "{fields}");
        assert!(text.contains(&format!("`{named}`")), "{text}");
    }
    // The files that a Python model includes, only when Python is what runs.
    let python = "python: {file: report.py, includes: [lib.py]}";
    let asked = told(report(&format!("code: {{{python}}}")).unsupported());
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].2.contains("`includes`"), "{asked:?}");
    let both = report(&format!("code: {{duckdb: report.sql, {python}}}"));
    assert_eq!(both.unsupported(), []);
}

/// An extension that nobody here knows is `T211`, and code for no engine of Mergus is `T201`.
#[test]
fn mg_req_0600_what_mergus_does_not_know_is_refused() {
    let sql = "code: {duckdb: report.sql}";
    assert_eq!(report(sql).unknown(), []);
    assert_eq!(report("code: {python: report.py}").unknown(), []);
    let required = "extensions: {org.example.nobody: {}}\nrequires: [org.example.nobody]";
    let asked = told(report(&format!("{sql}\n{required}")).unknown());
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!((asked[0].0.as_str(), asked[0].1), ("T211", Some(7)));
    assert!(asked[0].2.contains("org.example.nobody"), "{asked:?}");
    let asked = told(report("code: {postgres: report.sql}").unknown());
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!((asked[0].0.as_str(), asked[0].1), ("T201", Some(5)));
    // So is a check whose query no engine of Mergus runs, at its line.
    let of_check = |engine: &str| {
        let check = format!("{{type: query, name: odd, code: {{{engine}: report.sql}}}}");
        told(
            report(&format!(
                "{sql}\nchecks:\n  - {{type: rows, min: 1}}\n  - {check}"
            ))
            .unknown(),
        )
    };
    assert_eq!(of_check("duckdb"), []);
    let asked = of_check("postgres");
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!((asked[0].0.as_str(), asked[0].1), ("T201", Some(8)));
    // An external table has no code.
    let external = "pauta: 1\nname: raw.report\nexternal: true\ncolumns: {id: int64}\n";
    assert_eq!(one(external).unknown(), []);
}

/// MG-REQ-0604: the table that is there has each declared column, once, whose values fit in its
/// type, and may have others.
#[test]
fn mg_req_0604_an_external_table_has_what_it_declares() {
    let declared =
        "pauta: 1\nname: raw.report\nexternal: true\ncolumns:\n  Id: int64\n  día: date\n";
    let lines = one(declared);
    let given = |columns: &[(&str, &str)]| {
        let columns = columns.iter().map(|(name, data_type)| ResultColumn {
            name: (*name).to_owned(),
            data_type: (*data_type).to_owned(),
        });
        let faults = lines.check_external(&columns.collect::<Vec<_>>());
        let told = told(faults).into_iter();
        told.map(|(rule, line, _)| (rule, line)).collect::<Vec<_>>()
    };
    let of = |rule: &str, line| (rule.to_owned(), Some(line));
    let fine = [("ID", "INTEGER"), ("DÍA", "DATE"), ("more", "BLOB")];
    assert_eq!(given(&fine), []);
    assert_eq!(given(&fine[..1]), [of("T204", 6)]);
    let twice = [("id", "BIGINT"), ("ID", "BIGINT"), ("día", "DATE")];
    assert_eq!(given(&twice), [of("T204", 5)]);
    assert_eq!(given(&[("id", "VARCHAR"), fine[1]]), [of("T205", 5)]);
    let near = lines.check_external(&[ResultColumn {
        name: "ids".to_owned(),
        data_type: "BIGINT".to_owned(),
    }]);
    assert!(near[0].detail.to_string().contains("`ids`"), "{near:?}");
    assert_eq!(told(vec![lines.missing()])[0].0, "T217");
}
