//! The one form of a `.sql` model.

use mergus_project::{canonical_sql, read_sql_steps};

/// The canonical text of the model holding `text`.
#[cfg(test)]
fn canonical(text: &str) -> String {
    canonical_sql(&read_sql_steps(text).unwrap()).unwrap()
}

/// A model written by hand, with every kind of comment, header and text kept as it is.
const WRITTEN: &str = "-- What was sold\r\nWITH sales /* raw */ (id, note) AS NOT MATERIALIZED (\r\n\
\t SELECT id,\r\n\
\t   'a\n  b' AS note -- with )\r\n\
\r\n\
\t FROM erp__sales\r\n\
\r\n\
) -- after sales\r\n\
, /* two\r\n\
\x20    lines */ \"totals\" AS MATERIALIZED (SELECT $$x\n    y$$ AS \"odd\n name\" FROM sales)\r\n\
--\r\n\
SELECT *\r\n\
\x20 FROM totals\r\n\
;\r\n\
-- the end\r\n";

/// Its one form.
const FORM: &str = "-- What was sold\n\
-- raw\n\
WITH sales(id, note) AS NOT MATERIALIZED (\n    \
    SELECT id,\n      \
      'a\n  b' AS note -- with )\n\
\n    \
    FROM erp__sales\n\
),\n\
-- after sales\n\
-- two\n\
--     lines\n\
totals AS MATERIALIZED (\n    \
    SELECT $$x\n    y$$ AS \"odd\n name\" FROM sales\n\
)\n\
--\n\
SELECT *\n  \
    FROM totals\n\
\n\
-- the end\n";

#[test]
fn mg_req_0677_sql_steps_round_trip() {
    // MG-REQ-0677.2, .3, .5 and .6: one form, with no comment, header or literal lost.
    let form = canonical(WRITTEN);
    assert_eq!(form, FORM);
    let steps = read_sql_steps(WRITTEN).unwrap();
    assert_eq!(read_sql_steps(FORM).unwrap(), steps);
    assert_eq!(canonical(FORM), FORM);
    assert_eq!(steps.steps[0].header.columns, ["id", "note"]);
    assert_eq!(steps.steps[0].header.materialized, Some(false));
    // The same steps give the same bytes, whatever the layout.
    for text in [
        "WITH a AS (SELECT 1 AS id) SELECT * FROM a;",
        "with a as (\n        SELECT 1 AS id\n\n    )\n\n\n    SELECT * FROM a",
        "WITH a AS (\n    SELECT 1 AS id\n)\nSELECT * FROM a\n",
        // DuckDB accepts a comma after the last common table expression.
        "WITH a AS (SELECT 1 AS id), SELECT * FROM a",
    ] {
        assert_eq!(
            canonical(text),
            "WITH a AS (\n    SELECT 1 AS id\n)\nSELECT * FROM a\n"
        );
    }
    // The last step keeps its indentation, on lines of its own or after the `)`.
    let form = "WITH a AS (\n    SELECT 1 AS id\n)\nSELECT *\n    FROM a\n";
    for text in [
        "WITH a AS (SELECT 1 AS id)\n  SELECT *\n      FROM a",
        "WITH a AS (SELECT 1 AS id) SELECT *\n    FROM a",
    ] {
        assert_eq!(canonical(text), form, "{text}");
    }
    // The spaces after the `(` of a step are no indentation.
    let form = "WITH a AS (\n    SELECT 1 AS id,\n        2 AS n\n)\nSELECT * FROM a\n";
    let text = "WITH a AS (  SELECT 1 AS id,\n    2 AS n) SELECT * FROM a";
    assert_eq!(canonical(text), form);
    // The end of a line inside a literal is part of it.
    let literal = "SELECT 'a\r\nb' AS id,\r\n    2 AS n\r\n";
    let form = "SELECT 'a\r\nb' AS id,\n    2 AS n\n";
    assert_eq!(canonical(literal), form);
    // A name that is a word of SQL is quoted, as every other name that needs it.
    assert_eq!(
        canonical("WITH \"left\" AS (SELECT 1) SELECT * FROM \"left\""),
        "WITH \"left\" AS (\n    SELECT 1\n)\nSELECT * FROM \"left\"\n"
    );
}

#[test]
fn mg_req_0677_4_any_layout_of_a_query_is_accepted() {
    for model in [
        // MG-REQ-0671.1: no top-level `WITH`, so one step whose tables belong to it.
        "(WITH a AS (SELECT 1 AS id) SELECT * FROM a)\n",
        "(WITH a AS (SELECT 1 AS id) SELECT * FROM a) UNION ALL SELECT 2 AS id\n",
        // A last step that is a set operation.
        "WITH a AS (\n    SELECT 1 AS id\n)\nSELECT * FROM a UNION ALL SELECT * FROM a\n",
    ] {
        assert_eq!(canonical(model), model);
    }
}

/// The words a list of steps has are kept with it, `RECURSIVE` among them (MG-REQ-0630.2).
#[test]
fn mg_req_0677_a_recursive_list_keeps_its_word() {
    let form = "WITH RECURSIVE r AS (\n    SELECT 1 AS n UNION ALL SELECT n + 1 FROM r\n)\n\
                SELECT n FROM r LIMIT 3\n";
    assert_eq!(canonical(form), form);
}

/// What the steps of a model are gives its text back, whichever of them changes.
#[test]
fn mg_req_0377_model_steps_round_trip() {
    let mut read = read_sql_steps(FORM).unwrap();
    read.steps[1].text = "SELECT 1 AS id".to_owned();
    let text = canonical_sql(&read).unwrap();
    assert!(text.contains("totals AS MATERIALIZED (\n    SELECT 1 AS id\n)\n"));
    assert_eq!(read_sql_steps(&text), Some(read.clone()));
    // One whose text would close the `(` around it cannot be written.
    read.steps[1].text = "SELECT 1) SELECT (2".to_owned();
    assert_eq!(canonical_sql(&read), None);
}
