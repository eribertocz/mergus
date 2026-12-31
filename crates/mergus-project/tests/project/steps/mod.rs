//! The common table expressions of a model as Mergus shows them (MG-REQ-0671), and the one form
//! of the text of a `.sql` model (MG-REQ-0677).

mod form;

use mergus_project::{ModelLanguage, WrittenStep, read_sql_steps};

/// The name, the title and the text of each step.
fn shown(steps: &[WrittenStep]) -> Vec<(&str, Option<&str>, &str)> {
    let steps = steps.iter();
    steps
        .map(|step| {
            (
                step.name.as_str(),
                step.title.as_deref(),
                step.text.as_str(),
            )
        })
        .collect()
}

#[test]
fn mg_req_0671_model_is_ordered_steps() {
    let text = "-- What was sold\n--\n-- by store\nWITH sales AS (\n    \
                SELECT * FROM orders -- kept\n),\n/* Only\n     the open */\nopen AS (\n    \
                WITH inner_one AS (SELECT * FROM sales)\n    SELECT * FROM inner_one\n)\n\
                -- The result\nSELECT * FROM open\n";
    let found = read_sql_steps(text).unwrap();
    assert!(!found.recursive);
    assert_eq!(
        shown(&found.steps),
        [
            (
                "sales",
                Some("What was sold\n\nby store"),
                "SELECT * FROM orders -- kept"
            ),
            (
                "open",
                Some("Only\n    the open"),
                "WITH inner_one AS (SELECT * FROM sales)\nSELECT * FROM inner_one"
            ),
            ("", Some("The result"), "SELECT * FROM open"),
        ]
    );
    let mut steps = found.steps.iter();
    assert!(steps.all(|step| step.language == ModelLanguage::Sql));
    // Without a top-level `WITH`, one.
    let one = read_sql_steps("SELECT * FROM (WITH a AS (SELECT 1 AS x) FROM a)").unwrap();
    assert_eq!(one.steps.len(), 1);
    // MG-REQ-0671.3: a recursive list is accepted, with its word.
    let text = "WITH RECURSIVE r AS (SELECT 1 AS n UNION ALL SELECT n + 1 FROM r) SELECT n FROM r";
    let recursive = read_sql_steps(text).unwrap();
    assert!(recursive.recursive);
    assert_eq!(recursive.steps.len(), 2);
    // What is not a list of them is none.
    for text in [
        "",
        "-- nothing\n",
        ";\n",
        "WITH a (SELECT 1) SELECT 2",
        "WITH a AS (SELECT 1",
    ] {
        assert_eq!(read_sql_steps(text), None, "{text}");
    }
}
