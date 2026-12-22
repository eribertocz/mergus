//! A table or an alias inside a step may hide a name an operation writes there
//! (MG-REQ-0377.3), and the tables of a query between parentheses belong to its step.

use mergus_project::StepEdit;

use super::edit::{add, after, assert_edit, assert_refused, delete, edit, rename, shift};

/// Asserts that `edit` is refused because the step `step` would read another table by `name`.
fn captured(before: &str, edit: &StepEdit, step: &str, name: &str) {
    assert_refused(before, edit, "MG-0637", &["step `", step, "`"].concat());
    assert_refused(before, edit, "MG-0637", &["hides `", name, "`"].concat());
}

#[test]
fn mg_req_0377_3_a_name_a_step_would_read_otherwise_is_refused() {
    let reading = |inner: &str, first: &str| {
        "WITH first AS (SELECT * FROM erp__sales),\nb AS (\n    \
         WITH inner_one AS (SELECT 1 AS id), other AS (SELECT * FROM first)\n    \
         SELECT * FROM inner_one JOIN other USING (id)\n)\nSELECT * FROM b\n"
            .replace("inner_one", inner)
            .replace("first", first)
    };
    // A renamed step, an automatic name and a relation hidden by a table of the step itself.
    captured(
        &reading("base", "_step1"),
        &rename("_step1", "base"),
        "b",
        "base",
    );
    captured(
        &reading("_step1", "a"),
        &rename("a", "_step1"),
        "b",
        "_step1",
    );
    captured(&reading("_step2", "_step1"), &add(None), "b", "_step2");
    captured(&reading("erp__sales", "a"), &delete("a"), "b", "erp__sales");
    captured(
        &reading("c", "a").replace(
            "\nSELECT * FROM b\n",
            ",\nc AS (SELECT * FROM b)\nSELECT * FROM c\n",
        ),
        &shift("c", Some("a")),
        "b",
        "c",
    );
}

#[test]
fn mg_req_0377_3_an_alias_hides_a_name_and_a_later_table_does_not() {
    // A column whose qualifier an alias of an inner query hides.
    captured(
        "WITH a AS (SELECT 1 AS id)\nSELECT (SELECT a.id FROM stg_orders AS base) AS id FROM a\n",
        &rename("a", "base"),
        "_step2",
        "base",
    );
    // A table defined after the reference hides nothing.
    let after_it = "WITH a AS (SELECT 1 AS id),\nb AS (\n    WITH x AS (SELECT * FROM a), \
                    base AS (SELECT 2 AS id)\n    SELECT * FROM x JOIN base USING (id)\n)\n\
                    SELECT * FROM b\n";
    let (renamed, codes) = after(after_it, &rename("a", "base"));
    assert!(
        renamed.contains("SELECT * FROM base), base AS"),
        "{renamed}"
    );
    assert_eq!(codes, Vec::<&str>::new());
}

#[test]
fn mg_req_0377_2_a_step_after_a_model_between_parentheses() {
    // MG-REQ-0671.1: no top-level `WITH`, so one step whose tables belong to it.
    let model = "(WITH a AS (SELECT 1 AS id) SELECT * FROM a)\n";
    assert_edit(
        model,
        &add(Some("_step1")),
        "WITH _step1 AS (\n    (WITH a AS (SELECT 1 AS id) SELECT * FROM a)\n)\n\
         SELECT * FROM _step1\n",
    );
    assert_edit(model, &edit("_step1", None, model), model);
    // After another step DuckDB loses the tables of a `WITH` between parentheses.
    assert_edit(
        "WITH b AS (SELECT * FROM stg_orders)\nSELECT * FROM b\n",
        &edit(
            "_step2",
            None,
            "((WITH a AS (SELECT * FROM b) SELECT * FROM a))",
        ),
        "WITH b AS (\n    SELECT * FROM stg_orders\n)\nSELECT * FROM (\n\
         ((WITH a AS (SELECT * FROM b) SELECT * FROM a))\n)\n",
    );
}
