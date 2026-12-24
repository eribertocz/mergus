//! The operations on the steps of a model, which give its new text.

use mergus_project::{LayoutError, StepEdit, StepPlace, edit_sql_steps, read_sql_steps};

use super::{PARSER, PATH, errors, known};

/// The text of the model holding `before` after `edit`.
fn done(before: &str, edit: &StepEdit) -> Result<String, LayoutError> {
    edit_sql_steps(PATH, before, edit, &known(), &*PARSER)
}

/// The text of the model holding `before` after `edit`, and the codes of its errors.
pub(super) fn after(before: &str, edit: &StepEdit) -> (String, Vec<&'static str>) {
    let text = done(before, edit).unwrap();
    let steps = read_sql_steps(PATH, &text).unwrap();
    let names: Vec<&str> = steps.iter().map(|step| step.name.as_str()).collect();
    assert_eq!(names.last(), Some(&&*format!("_step{}", names.len())));
    let codes = errors(&text).iter().map(|problem| problem.code()).collect();
    (text, codes)
}

/// Asserts that `edit` turns `before` into the valid model `expected`.
pub(super) fn assert_edit(before: &str, edit: &StepEdit, expected: &str) {
    assert_eq!(
        after(before, edit),
        (expected.to_owned(), vec![]),
        "{edit:?}"
    );
}

/// Asserts that `edit` on the model holding `before` fails with `code`, whose message holds
/// `says`.
pub(super) fn assert_refused(before: &str, edit: &StepEdit, code: &str, says: &str) {
    let Err(LayoutError::Invalid(problems)) = done(before, edit) else {
        panic!("{edit:?} was done");
    };
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].code(), code, "{problems:?}");
    let message = problems[0].to_string();
    assert!(
        message.contains(says) && message.contains(PATH),
        "{message}"
    );
}

pub(super) fn add(after: Option<&str>) -> StepEdit {
    StepEdit::Add {
        place: place(after),
    }
}

fn place(after: Option<&str>) -> StepPlace {
    after.map_or(StepPlace::First, |name| StepPlace::After(name.to_owned()))
}

pub(super) fn delete(name: &str) -> StepEdit {
    StepEdit::Delete {
        name: name.to_owned(),
    }
}

pub(super) fn shift(name: &str, after: Option<&str>) -> StepEdit {
    StepEdit::Move {
        name: name.to_owned(),
        place: place(after),
    }
}

pub(super) fn rename(name: &str, to: &str) -> StepEdit {
    StepEdit::Rename {
        name: name.to_owned(),
        to: to.to_owned(),
    }
}

pub(super) fn edit(name: &str, title: Option<&str>, text: &str) -> StepEdit {
    StepEdit::Edit {
        name: name.to_owned(),
        title: title.map(str::to_owned),
        text: text.to_owned(),
    }
}

/// A model of one step on a raw table.
pub(super) const ONE: &str = "SELECT erp__sales.id FROM erp__sales\n";

/// A model of three steps, one of them named by the user.
const THREE: &str = "-- Sales\n\
WITH _step1 AS (\n    SELECT s.*, erp__stores.city\n    FROM raw.erp__stores\n    \
JOIN raw.erp__sales AS s USING (id)\n),\n\
big AS NOT MATERIALIZED (\n    SELECT _step1.id, _step1.* EXCLUDE (id)\n    FROM _step1\n    \
WHERE id > (SELECT avg(_step1.id) FROM _step1)\n)\n\
SELECT big.id FROM big JOIN _step1 USING (id)\n";

#[test]
fn mg_req_0377_model_steps_round_trip() {
    // MG-REQ-0377.2: a new step after another, between two, and first.
    assert_edit(
        ONE,
        &add(Some("_step1")),
        "WITH _step1 AS (\n    SELECT erp__sales.id FROM erp__sales\n)\nSELECT * FROM _step1\n",
    );
    assert_edit(
        ONE,
        &add(None),
        "WITH _step1 AS (\n    SELECT * FROM erp__sales\n)\nSELECT _step1.id FROM _step1\n",
    );
    assert_edit(
        "SELECT 2 AS id\n",
        &add(Some("_step1")),
        "WITH _step1 AS (\n    SELECT 2 AS id\n)\nSELECT * FROM _step1\n",
    );
    // The former first step reads nothing, so it is left as written.
    assert_eq!(
        after("SELECT 2 AS id\n", &add(None)),
        (
            "WITH _step1 AS (\n    SELECT 1 AS id\n)\nSELECT 2 AS id\n".to_owned(),
            vec!["MG-0636"]
        )
    );
    let (three, codes) = after(THREE, &add(Some("_step1")));
    assert_eq!(codes, Vec::<&str>::new());
    assert!(
        three.contains(
            "),\n_step2 AS (\n    SELECT * FROM _step1\n),\nbig AS NOT MATERIALIZED (\n    \
             SELECT _step2.id, _step2.* EXCLUDE (id)\n    FROM _step2\n    \
             WHERE id > (SELECT avg(_step2.id) FROM _step2)\n)\n\
             SELECT big.id FROM big JOIN _step1 USING (id)\n"
        ),
        "{three}"
    );
    // MG-REQ-0377.3: the automatic names follow their positions, and so do the references.
    let (first, codes) = after(THREE, &add(None));
    assert_eq!(codes, Vec::<&str>::new());
    assert!(
        first.starts_with(
            "WITH _step1 AS (\n    SELECT * FROM raw.erp__stores\n),\n-- Sales\n_step2 AS (\n    \
             SELECT s.*, _step1.city\n    FROM _step1\n    JOIN raw.erp__sales AS s USING (id)\n)"
        ) && first.ends_with("SELECT big.id FROM big JOIN _step2 USING (id)\n"),
        "{first}"
    );
}

/// The final `;` goes, and the comment after it stays.
#[test]
fn mg_req_0677_2_the_text_of_an_edit_is_kept_in_its_form() {
    assert_edit(
        ONE,
        &edit("_step1", None, "SELECT 2 AS x; -- why\n"),
        "SELECT 2 AS x -- why\n",
    );
}

#[test]
fn mg_req_0377_3_rename_and_move() {
    let (renamed, codes) = after(THREE, &rename("_step1", "sales"));
    assert_eq!(codes, Vec::<&str>::new());
    assert!(!renamed.contains("_step1"), "{renamed}");
    assert!(renamed.contains("-- Sales\nWITH sales AS (\n"), "{renamed}");
    assert!(
        renamed.contains("SELECT sales.id, sales.* EXCLUDE (id)\n"),
        "{renamed}"
    );
    // A raw table of the same name is another table.
    assert_edit(
        "WITH erp__sales AS (\n    SELECT * FROM raw.erp__sales\n)\nSELECT * FROM erp__sales\n",
        &rename("erp__sales", "base"),
        "WITH base AS (\n    SELECT * FROM raw.erp__sales\n)\nSELECT * FROM base\n",
    );
    // Renamed back, the text is the same.
    assert_eq!(done(&renamed, &rename("sales", "_step1")).unwrap(), THREE);
    // A name with errors is written, and the errors are in the result.
    let (invalid, codes) = after(THREE, &rename("big", "Big"));
    assert!(invalid.contains("JOIN _step1") && invalid.contains("\nBig AS NOT"));
    assert_eq!(codes, ["MG-0634"]);

    let chain = "WITH a AS (\n    SELECT * FROM erp__sales\n),\nb AS (\n    SELECT a.id FROM a\n),\n\
                 c AS (\n    SELECT b.id + 1 AS id FROM b\n)\nSELECT * FROM c\n";
    // Later: the steps around its old place and those around its new one are chained.
    assert_edit(
        chain,
        &shift("b", Some("c")),
        "WITH a AS (\n    SELECT * FROM erp__sales\n),\nc AS (\n    SELECT a.id + 1 AS id FROM a\n\
         ),\nb AS (\n    SELECT c.id FROM c\n)\nSELECT * FROM b\n",
    );
    // First: it reads what the first step read.
    assert_edit(
        chain,
        &shift("b", None),
        "WITH b AS (\n    SELECT erp__sales.id FROM erp__sales\n),\na AS (\n    SELECT * FROM b\n\
         ),\nc AS (\n    SELECT a.id + 1 AS id FROM a\n)\nSELECT * FROM c\n",
    );
    // Last: its name is not written, and the former last step is a step of its own.
    assert_edit(
        chain,
        &shift("c", Some("_step4")),
        "WITH a AS (\n    SELECT * FROM erp__sales\n),\nb AS (\n    SELECT a.id FROM a\n),\n\
         _step3 AS (\n    SELECT * FROM b\n)\nSELECT _step3.id + 1 AS id FROM _step3\n",
    );
    // To its own place: nothing changes.
    assert_edit(chain, &shift("b", Some("a")), chain);
}

#[test]
fn mg_req_0377_4_delete() {
    let (without, codes) = after(THREE, &delete("big"));
    assert_eq!(codes, Vec::<&str>::new());
    assert!(
        without.ends_with(")\nSELECT _step1.id FROM _step1 JOIN _step1 USING (id)\n"),
        "{without}"
    );
    // The first one: the next reads the first relation it read, in the order of the text.
    assert_edit(
        "WITH a AS (\n    SELECT * FROM stg_orders\n),\nb AS (\n    SELECT a.id FROM a\n)\n\
         SELECT * FROM b\n",
        &delete("a"),
        "WITH b AS (\n    SELECT stg_orders.id FROM stg_orders\n)\nSELECT * FROM b\n",
    );
    // Every other step that read it reads that relation too.
    assert_edit(
        "WITH a AS (\n    SELECT * FROM stg_orders\n),\nb AS (\n    SELECT a.id FROM a\n)\n\
         SELECT b.id FROM b JOIN a USING (id)\n",
        &delete("a"),
        "WITH b AS (\n    SELECT stg_orders.id FROM stg_orders\n)\n\
         SELECT b.id FROM b JOIN stg_orders USING (id)\n",
    );
    // It read none: the next one is left as written.
    let (left, codes) = after(
        "WITH a AS (SELECT 1 AS id), b AS (SELECT * FROM a) SELECT * FROM b",
        &delete("a"),
    );
    assert_eq!(
        left,
        "WITH b AS (\n    SELECT * FROM a\n)\nSELECT * FROM b\n"
    );
    assert_eq!(codes, ["MG-0313"]);
    // The last one: the step before it is the result.
    assert_edit(
        "WITH a AS (\n    -- one\n    WITH x AS (SELECT 1 AS id) SELECT * FROM x\n)\n\
         SELECT * FROM a\n",
        &delete("_step2"),
        "-- one\nSELECT * FROM (\nWITH x AS (SELECT 1 AS id) SELECT * FROM x\n)\n",
    );
    // MG-REQ-0377.5: a model never has zero steps.
    assert_edit(ONE, &delete("_step1"), "SELECT * FROM erp__sales\n");
    assert_edit("SELECT 2 AS x\n", &delete("_step1"), "SELECT 1 AS id\n");
}

#[test]
fn mg_req_0377_8_an_operation_that_cannot_be_done_is_refused() {
    // MG-REQ-0377.1: the client gives a title and a text; Mergus writes the code around it.
    let (edited, codes) = after(
        THREE,
        &edit(
            "big",
            Some("Only big\n\nones"),
            "\n      SELECT *\n        FROM _step1 ;\n",
        ),
    );
    assert_eq!(codes, Vec::<&str>::new());
    assert!(
        edited.contains(
            "),\n-- Only big\n--\n-- ones\nbig AS NOT MATERIALIZED (\n    SELECT *\n      \
             FROM _step1\n)\nSELECT"
        ),
        "{edited}"
    );
    // A step may name what does not exist yet.
    let (_, codes) = after(THREE, &edit("_step1", None, "SELECT * FROM soon_there"));
    assert_eq!(codes, ["MG-0313"]);
    // A text that is not exactly one query.
    for wrong in ["SELECT 1; SELECT 2", "", "SELEC 1", "DROP TABLE x"] {
        assert_refused(THREE, &edit("big", None, wrong), "MG-0314", "");
    }

    let refused = |edit: &StepEdit, says: &str| assert_refused(THREE, edit, "MG-0637", says);
    refused(&edit("small", None, "SELECT 1"), "no step `small`");
    refused(&add(Some("small")), "no step `small`");
    refused(&shift("big", Some("small")), "no step `small`");
    refused(&shift("big", Some("big")), "after itself");
    refused(&delete("small"), "no step `small`");
    refused(&rename("small", "x"), "no step `small`");
    refused(&rename("big", ""), "cannot be empty");
    refused(&rename("_step3", "result"), "rename the model");
    let columns = "WITH a(x) AS (SELECT 1) SELECT * FROM a";
    assert_refused(
        columns,
        &shift("a", Some("_step2")),
        "MG-0637",
        "column list",
    );
    for unreadable in [
        "",
        "WITH RECURSIVE a AS (SELECT 1) SELECT * FROM a",
        "SELECT 'x",
    ] {
        assert_refused(unreadable, &add(None), "MG-0637", "cannot be read");
    }
}
