//! The one form of a `.sql` model and the code of its fingerprint.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::{ProjectError, canonical_sql, read_layout, read_sql_steps};
use mergus_runtime::model_code;

use super::{PATH, ROOT, found, project};

/// The canonical text of the model holding `text`.
fn canonical(text: &str) -> String {
    canonical_sql(PATH, &read_sql_steps(PATH, text).unwrap()).unwrap()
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
    let steps = read_sql_steps(PATH, WRITTEN).unwrap();
    assert_eq!(read_sql_steps(PATH, FORM).unwrap(), steps);
    assert_eq!(canonical(FORM), FORM);
    assert_eq!(steps[0].header.columns, ["id", "note"]);
    assert_eq!(steps[0].header.materialized, Some(false));
    // MG-REQ-0677.4: any layout is accepted, and the form is the same query.
    assert_eq!(found(WRITTEN), []);
    let parser = RealSqlParser::new();
    let code = |text: &str| model_code(&parser, PATH, text).unwrap();
    assert_eq!(code(WRITTEN), code(FORM));
    // The same steps give the same bytes, whatever the layout.
    for text in [
        "WITH a AS (SELECT 1 AS id) SELECT * FROM a;",
        "with a as (\n        SELECT 1 AS id\n\n    )\n\n\n    SELECT * FROM a",
        "WITH a AS (\n    SELECT 1 AS id\n)\nSELECT * FROM a\n",
    ] {
        assert_eq!(
            canonical(text),
            "WITH a AS (\n    SELECT 1 AS id\n)\nSELECT * FROM a\n"
        );
    }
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
        assert_eq!(found(model), [], "{model}");
        assert_eq!(canonical(model), model);
    }
}

#[test]
fn mg_req_0677_4_two_files_of_one_model_rejected() {
    let files = project("SELECT 1 AS id\n");
    let root = Path::new(ROOT);
    files
        .write(&root.join("models/marts/fact_sales.py"), b"")
        .unwrap();
    let error = read_layout(&files, root).unwrap_err().to_string();
    let Err(mergus_project::LayoutError::Invalid(problems)) = read_layout(&files, root) else {
        panic!("{error}");
    };
    assert_eq!(
        problems,
        [ProjectError::TwoLanguages {
            name: "fact_sales".to_owned(),
            first: "models/marts/fact_sales.py".to_owned(),
            second: PATH.to_owned(),
        }]
    );
    assert_eq!(problems[0].code(), "MG-0639");
}

#[test]
fn mg_req_0678_fingerprint_ignores_sql_layout() {
    let parser = RealSqlParser::new();
    let code = |text: &str| model_code(&parser, PATH, text).unwrap();
    let plain = code("WITH a AS (SELECT id FROM erp__sales) SELECT * FROM a");
    for same in [
        "-- A title\nWITH a AS (\n    SELECT id -- a note\n    FROM erp__sales\n)\n\
         /* Another */\nSELECT * FROM a\n",
        "with a as (select id from erp__sales)\r\nselect * from a;\r\n",
    ] {
        assert_eq!(code(same), plain, "{same}");
    }
    for other in [
        "WITH b AS (SELECT id FROM erp__sales) SELECT * FROM b",
        "WITH a AS (SELECT id FROM erp__stores) SELECT * FROM a",
    ] {
        assert_ne!(code(other), plain, "{other}");
    }
}
