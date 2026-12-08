//! The results of the models under their stored names (MG-REQ-0639): a later column whose
//! name equals an earlier one, letter case aside, is stored as `<name>_<n>`, as
//! `mergus-plan` numbers it, so that DuckDB tells the columns apart.

use arrow::datatypes::SchemaRef;
use std::fmt::Write as _;

use mergus_plan::{Numbered, renumbered, stored_names};
use mergus_ports::ResultColumn;
use mergus_runtime::stored_schema;

/// `columns`, the result of the step `step` of `model` as DuckDB describes it, under their
/// stored names; the columns of it stored under a numbered name are added to `numbered`.
pub(crate) fn stored_columns(
    model: &str,
    step: &str,
    columns: Vec<ResultColumn>,
    numbered: &mut Vec<Numbered>,
) -> Vec<ResultColumn> {
    let names: Vec<&str> = columns.iter().map(|column| column.name.as_str()).collect();
    numbered.extend(renumbered(model, step, &names));
    let stored = stored_names(&names);
    columns
        .into_iter()
        .zip(stored)
        .map(|(column, name)| ResultColumn { name, ..column })
        .collect()
}

/// `schema`, the result of the step `step` of the Polars model `model` as the step plans it,
/// under its stored names; the columns of it stored under a numbered name are added to
/// `numbered`.
pub(crate) fn stored_result(
    model: &str,
    step: &str,
    schema: &SchemaRef,
    numbered: &mut Vec<Numbered>,
) -> SchemaRef {
    let names: Vec<&str> = schema
        .fields()
        .iter()
        .map(|field| field.name().as_str())
        .collect();
    numbered.extend(renumbered(model, step, &names));
    stored_schema(schema)
}

/// What the run report says of the columns `numbered` stored under a numbered name: one line
/// each (MG-REQ-0639.4).
pub(crate) fn lines(numbered: &[Numbered]) -> String {
    let mut text = String::new();
    for line in numbered {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{line}");
    }
    text
}
