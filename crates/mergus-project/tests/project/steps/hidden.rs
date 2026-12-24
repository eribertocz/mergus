//! A table or an alias inside a step may hide a name an operation writes there
//! (MG-REQ-0377.3), and the tables of a query between parentheses belong to its step.

use mergus_project::StepEdit;

use super::edit::{add, after, assert_edit, assert_refused, delete, edit, rename, shift};
use super::found;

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

#[test]
fn mg_req_0676_1_a_recursive_query_of_a_step_reads_itself() {
    let model = "WITH a AS (SELECT * FROM erp__sales),\nb AS (\n    WITH RECURSIVE r AS (\n        \
                 SELECT id FROM a UNION ALL SELECT id + 1 FROM r WHERE id < 3\n    )\n    \
                 SELECT * FROM r\n)\nSELECT * FROM b\n";
    assert_eq!(found(model), []);
    // So the first relation it reads is another one, which the next step reads without it.
    assert_edit(
        "WITH a AS (\n    WITH RECURSIVE r AS (SELECT 1 AS id UNION ALL SELECT id + 1 FROM r)\n    \
         SELECT * FROM r JOIN stg_orders USING (id)\n)\nSELECT * FROM a\n",
        &delete("a"),
        "SELECT * FROM stg_orders\n",
    );
}

#[test]
fn mg_req_0377_3_only_the_qualifier_of_a_column_is_renamed() {
    // A column with the name of its step.
    assert_edit(
        "WITH id AS (\n    SELECT 1 AS id\n)\nSELECT id, id.id FROM id\n",
        &rename("id", "base"),
        "WITH base AS (\n    SELECT 1 AS id\n)\nSELECT id, base.id FROM base\n",
    );
    // A qualifier with its schema is one name, and that of another schema is not it.
    assert_edit(
        "SELECT raw.erp__sales.id FROM raw.erp__sales\n",
        &add(None),
        "WITH _step1 AS (\n    SELECT * FROM raw.erp__sales\n)\nSELECT _step1.id FROM _step1\n",
    );
    // A table DuckDB reads without a place in the text.
    assert_edit(
        "WITH a AS (\n    SELECT 1 AS id\n)\nFROM (DESCRIBE a)\n",
        &rename("a", "base"),
        "WITH base AS (\n    SELECT 1 AS id\n)\nFROM (DESCRIBE base)\n",
    );
}
