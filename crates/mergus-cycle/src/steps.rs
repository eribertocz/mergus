//! The operations on the steps of a model, which write its file (MG-REQ-0377): the UI and the
//! MCP adapter use them, so that no client writes the code around a step.

use mergus_contracts::text;
use std::path::Path;

use mergus_ports::{PortError, message};
use mergus_project::{
    KnownTables, LayoutError, Model, ModelLanguage, ProjectError, StepEdit, StepEditError,
    StepEditRefusal, WrittenStep, edit_sql_steps, read_configuration, read_layout,
    read_python_steps, read_sql_steps,
};

use crate::{ReadError, ReadPorts, read_project};

/// A model after an operation wrote its file (MG-REQ-0377.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditedModel {
    /// Its steps, in order; none when the text saved for a `.py` model is not valid Python.
    pub steps: Vec<WrittenStep>,
    /// The errors `mergus validate` and `mergus plan` report for its file, or those of the
    /// configuration when they keep its file from being checked; none when it is valid.
    pub problems: Vec<ProjectError>,
}

/// Does `edit` on the steps of the `.sql` model `model` of the project at `root` and writes its
/// file in the form of MG-REQ-0677 (MG-REQ-0377.1 to MG-REQ-0377.6). The new file may have
/// errors: they are in the result.
///
/// # Errors
///
/// Writes nothing and fails with [`LayoutError::Invalid`] carrying the errors of the layout, a
/// [`StepEditError`] when the operation cannot be done, or the error of a text that is not
/// exactly one query (MG-REQ-0377.8); and with [`LayoutError::Port`] when a port fails or the
/// new text does not read back (MG-REQ-0677.7).
pub fn edit_model_steps(
    ports: &ReadPorts<'_>,
    root: &Path,
    model: &str,
    edit: &StepEdit,
) -> Result<EditedModel, LayoutError> {
    let layout = read_layout(ports.files, root)?;
    let found = find(&layout.models, model)?;
    if found.language != ModelLanguage::Sql {
        return Err(refused(&found.path, StepEditRefusal::Python));
    }
    let file = root.join(&found.path);
    let bytes = ports.files.read(&file)?;
    let text = String::from_utf8(bytes).map_err(|_| {
        let why = text!("cycle-not-utf8");
        refused(&found.path, StepEditRefusal::Unreadable(why))
    })?;
    // Without a valid configuration only the two spellings of one raw table are not known as
    // the same relation.
    let known = read_configuration(ports.files, root)
        .map(|configuration| KnownTables::new(&layout, &configuration))
        .unwrap_or_default();
    let text = edit_sql_steps(&found.path, &text, edit, &known, ports.parser)?;
    ports.files.write(&file, text.as_bytes())?;
    Ok(EditedModel {
        steps: read_sql_steps(&found.path, &text)?,
        problems: problems(ports, root, found)?,
    })
}

/// Writes `text`, unchanged, as the whole file of the `.py` model `model` of the project at
/// `root` (MG-REQ-0377.7).
///
/// # Errors
///
/// Writes nothing and fails with [`LayoutError::Invalid`] carrying the errors of the layout or
/// a [`StepEditError`] when the project has no such `.py` model, and with
/// [`LayoutError::Port`] without a Python parser or when a port fails.
pub fn save_python_model(
    ports: &ReadPorts<'_>,
    root: &Path,
    model: &str,
    text: &str,
) -> Result<EditedModel, LayoutError> {
    let layout = read_layout(ports.files, root)?;
    let found = find(&layout.models, model)?;
    if found.language != ModelLanguage::Python {
        return Err(refused(&found.path, StepEditRefusal::Sql));
    }
    let python = ports
        .python
        .ok_or_else(|| PortError::Failed(message!("cycle-no-python-reads", path = &found.path)))?;
    ports
        .files
        .write(&root.join(&found.path), text.as_bytes())?;
    let steps = match read_python_steps(&found.path, text.as_bytes(), python) {
        Ok(steps) => steps,
        // The syntax error is one of the problems.
        Err(LayoutError::Invalid(_)) => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok(EditedModel {
        steps,
        problems: problems(ports, root, found)?,
    })
}

/// The model `name` of `models`.
fn find<'a>(models: &'a [Model], name: &str) -> Result<&'a Model, LayoutError> {
    let found = models.iter().find(|model| model.name == name);
    found.ok_or_else(|| refused("code/models", StepEditRefusal::NoModel(name.to_owned())))
}

/// The error of an operation on the model at `path` that cannot be done (MG-REQ-0377.8).
fn refused(path: &str, reason: StepEditRefusal) -> LayoutError {
    let error = StepEditError {
        path: path.to_owned(),
        reason,
    };
    LayoutError::Invalid(vec![error.into()])
}

/// The errors of `model` in stage 1 of the project at `root`: those of its file and the cycles
/// it is in. Without a valid configuration no model is checked: its errors are the result.
fn problems(
    ports: &ReadPorts<'_>,
    root: &Path,
    model: &Model,
) -> Result<Vec<ProjectError>, LayoutError> {
    let files = match read_project(ports, root) {
        Ok(_) => return Ok(Vec::new()),
        Err(ReadError::Unreadable(error)) => return Err(error),
        Err(ReadError::Invalid(files)) => files,
    };
    let configured = match read_configuration(ports.files, root) {
        Err(LayoutError::Invalid(problems)) => return Ok(problems),
        other => other.map(|_| files)?,
    };
    let of_model = |problem: &ProjectError| match problem {
        ProjectError::ModelCycle { models, .. } => models.contains(&model.name),
        problem => problem.path() == model.path,
    };
    Ok(configured
        .into_iter()
        .flat_map(|file| file.errors)
        .filter(of_model)
        .collect())
}
