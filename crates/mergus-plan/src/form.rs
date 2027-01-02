//! The one form of the `.sql` file of a model, which gives the same model (MG-REQ-0677).

use mergus_ports::SqlParser;

use mergus_project::{
    Declaration, Layout, LayoutError, Model, canonical_sql, read_query, read_sql_steps,
};

use crate::code::sql_code;

/// What the form of a text is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Form {
    /// The text itself, or one whose steps cannot be told apart, which stays as it is.
    Same,
    /// Another text of the same model.
    Written(String),
    /// Another text that would not be the same model, which is a defect of Mergus.
    Different,
}

/// The form of `text`, the SQL of `model` of `layout`.
///
/// # Errors
///
/// Fails when `parser` cannot be reached.
pub fn form_of(
    model: &Model,
    layout: &Layout,
    text: &str,
    parser: &dyn SqlParser,
) -> Result<Form, LayoutError> {
    let code = |declaration: &Declaration| -> Result<Option<String>, LayoutError> {
        let read = read_query(declaration, &layout.declarations, parser)?;
        Ok(read.and_then(Result::ok).map(|query| sql_code(&query.tree)))
    };
    let (Some(before), Some(steps)) = (code(&model.declaration)?, read_sql_steps(text)) else {
        return Ok(Form::Same);
    };
    let Some(written) = canonical_sql(&steps) else {
        return Ok(Form::Different);
    };
    if written == text {
        return Ok(Form::Same);
    }
    let mut declaration = model.declaration.clone();
    declaration.with_code(&written);
    Ok(match code(&declaration)? == Some(before) {
        true => Form::Written(written),
        false => Form::Different,
    })
}
