//! The tests of a model, from its effective options (MG-REQ-0333, MG-REQ-0806).

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::BTreeSet;

use mergus_ports::{PortError, SqlParser};
use mergus_project::{Effective, LayoutError, ModelOptions, Origin, ProjectError};
use serde_json::Value;

use crate::syntax::{named, named_by_table, parse_table, table_text, texts};
use crate::{Action, Check, CheckContext, LocatedError, parse_check};

/// One parsed test and where it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckEntry {
    /// The TOML of the item alone (MG-REQ-0806.5), or the entry of the list, as written.
    pub text: String,
    /// The parsed check.
    pub check: Check,
    /// Where it is written.
    pub origin: Origin,
}

/// Why the tests of a model cannot be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    /// The SQL parser cannot be reached.
    Port(#[from] PortError),
    /// Some tests are invalid: every error, in the order of the tests.
    Invalid(Vec<LocatedError>),
}

impl Told for ReadError {
    fn text(&self) -> Text {
        match self {
            Self::Port(error) => error.text(),
            Self::Invalid(error) => text!("quality-invalid", value = error.len()),
        }
    }
}

displayed!(ReadError);

/// Reads every test of `model`, those of `checks` and then those of `warnings`, each in the
/// order of its effective option (MG-REQ-0806.1).
///
/// # Errors
///
/// Fails with [`ReadError::Port`] when the parser cannot be reached, and with
/// [`ReadError::Invalid`] holding the error of every test that is not valid.
pub fn read_checks(
    model: &ModelOptions,
    context: &CheckContext<'_>,
) -> Result<Vec<CheckEntry>, ReadError> {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for (option, action) in [("checks", Action::Block), ("warnings", Action::Warn)] {
        let settings = match model.options.get(option) {
            Some(Effective::List(settings)) => settings.as_slice(),
            Some(Effective::Single(setting)) => std::slice::from_ref(setting),
            None => &[],
        };
        for setting in settings {
            let (text, parsed) = match &setting.value {
                Value::String(text) => (text.clone(), parse_check(text, context)?),
                table => (table_text(table), parse_table(table, action, context)?),
            };
            let origin = setting.origin.clone();
            match parsed {
                Ok(check) => entries.push(CheckEntry {
                    text,
                    check,
                    origin,
                }),
                Err(error) => errors.push(LocatedError { origin, error }),
            }
        }
    }
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(ReadError::Invalid(errors))
    }
}

/// The other models of `models` that the tests of `model` name, those of `checks` and of
/// `warnings`: each `relationship` reads the one it names (MG-REQ-0803.4). A test that is not
/// valid names none.
#[must_use]
pub fn named_models(model: &ModelOptions, models: &BTreeSet<String>) -> BTreeSet<String> {
    let settings = ["checks", "warnings"]
        .into_iter()
        .filter_map(|option| model.options.get(option))
        .flat_map(|effective| match effective {
            Effective::List(settings) => settings.as_slice(),
            Effective::Single(setting) => std::slice::from_ref(setting),
        });
    settings
        .filter_map(|setting| match &setting.value {
            Value::String(text) => named(text, models),
            table => named_by_table(table, models),
        })
        .filter(|name| *name != model.name)
        .collect()
}

/// Checks the tests of every model of `models`, the whole project (MG-REQ-0806.7), and returns
/// for each, in order, the texts its fingerprint takes (MG-REQ-0806.8).
///
/// # Errors
///
/// Fails with [`LayoutError::Port`] when `parser` cannot be reached, and with
/// [`LayoutError::Invalid`] holding the error of every test that is not valid, once however
/// many models inherit it, by file and line.
pub fn model_tests(
    models: &[ModelOptions],
    parser: &dyn SqlParser,
) -> Result<Vec<Vec<String>>, LayoutError> {
    let names: BTreeSet<String> = models.iter().map(|model| model.name.clone()).collect();
    let context = CheckContext {
        parser,
        models: &names,
    };
    let mut tests = Vec::with_capacity(models.len());
    let mut problems: Vec<ProjectError> = Vec::new();
    for model in models {
        match read_checks(model, &context) {
            Ok(entries) => {
                tests.push(texts(entries.iter().map(|entry| &entry.check), parser)?);
            }
            Err(ReadError::Port(error)) => return Err(LayoutError::Port(error)),
            Err(ReadError::Invalid(errors)) => {
                for problem in errors.into_iter().map(ProjectError::from) {
                    if !problems.contains(&problem) {
                        problems.push(problem);
                    }
                }
            }
        }
    }
    if problems.is_empty() {
        return Ok(tests);
    }
    problems.sort_by(|left, right| (left.path(), left.line()).cmp(&(right.path(), right.line())));
    Err(LayoutError::Invalid(problems))
}
