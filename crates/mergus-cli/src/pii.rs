//! The PII checks of stage 2: the `pii` option of each model (MG-REQ-1035.5), raised when the
//! plan is built, before the gold gate of stage 4 (MG-REQ-1036.1).

use std::collections::BTreeMap;

use mergus_ports::SqlParser;
use mergus_project::{ReadProject, Source};
use mergus_publish::{PiiModel, ProjectPii};

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::models::Project;

/// The labels of `models` and the raw tables of `sources`, or one diagnostic per `MG-1011`
/// and `MG-1012` error of their `pii` options (MG-REQ-1035.5, MG-REQ-1035.7).
///
/// # Errors
///
/// Fails with [`CliError::Internal`] when the parser cannot be reached.
fn stage2<'a>(
    parser: &dyn SqlParser,
    models: impl IntoIterator<Item = PiiModel<'a>>,
    sources: &[Source],
) -> Result<Result<ProjectPii, Vec<Diagnostic>>, CliError> {
    let models: Vec<PiiModel<'a>> = models.into_iter().collect();
    let pii = ProjectPii::of(&models, sources, parser, &BTreeMap::new())
        .map_err(|error| CliError::Internal(error.to_string()))?;
    let errors = match pii {
        Ok(pii) => {
            let unknown = pii.unknown_columns();
            if unknown.is_empty() {
                return Ok(Ok(pii));
            }
            unknown
        }
        Err(errors) => errors,
    };
    Ok(Err(errors
        .iter()
        .map(|error| Diagnostic::of_code(error.code(), error.to_string()))
        .collect()))
}

/// [`stage2`] for the models of the read project `read`.
///
/// # Errors
///
/// As [`stage2`].
pub(crate) fn of_read(
    parser: &dyn SqlParser,
    read: &ReadProject,
) -> Result<Result<ProjectPii, Vec<Diagnostic>>, CliError> {
    let models = read.models.iter().map(|model| PiiModel {
        options: &model.options,
        code: &model.code,
        inputs: &model.inputs,
    });
    stage2(parser, models, &read.configuration.sources)
}

/// [`stage2`] for the models of `project`, whose sources are `sources`.
///
/// # Errors
///
/// As [`stage2`].
pub(crate) fn of_project(
    parser: &dyn SqlParser,
    project: &Project,
    sources: &[Source],
) -> Result<Result<ProjectPii, Vec<Diagnostic>>, CliError> {
    let models = project.models.iter().map(|model| PiiModel {
        options: &model.options,
        code: &model.code,
        inputs: &model.inputs,
    });
    stage2(parser, models, sources)
}
