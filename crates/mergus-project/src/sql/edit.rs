//! The operations on the steps of a `.sql` model (MG-REQ-0377): each takes the text of the
//! model and gives its new text, in the form of MG-REQ-0677, with the names and the references
//! of its steps rewritten.

use mergus_contracts::text;
use mergus_ports::{PortError, SqlParser, message};

use super::chained::Chained;
use super::steps::{Unread, locate};
use super::tree::one_query;
use super::write::{as_last, stored, write_sql_steps};
use super::{KnownTables, WrittenStep, parse};
use crate::{LayoutError, StepEditError, StepEditRefusal};

/// Where a step goes (MG-REQ-0377.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepPlace {
    /// Before every other step.
    First,
    /// Directly after the step of this name.
    After(String),
}

/// One operation on the steps of a `.sql` model (MG-REQ-0377). A step is named as the model
/// shows it: the last one `_step<N>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepEdit {
    /// Adds a step that reads the one before it.
    Add {
        /// Where the new step goes.
        place: StepPlace,
    },
    /// Replaces the title and the text of a step.
    Edit {
        /// The step.
        name: String,
        /// Its new title, without comment markers.
        title: Option<String>,
        /// Its new text: one query.
        text: String,
    },
    /// Renames a step.
    Rename {
        /// The step.
        name: String,
        /// Its new name.
        to: String,
    },
    /// Moves a step.
    Move {
        /// The step.
        name: String,
        /// Where it goes.
        place: StepPlace,
    },
    /// Deletes a step.
    Delete {
        /// The step.
        name: String,
    },
}

/// Returns the text of the `.sql` model at `path` holding `text` after `edit`, parsed by
/// `parser`. `known` says when two names are the same raw table.
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying a [`StepEditError`] when the operation cannot
/// be done, or a [`ProjectError::ForbiddenSql`](crate::ProjectError::ForbiddenSql) when the new text of a step is not exactly one
/// query (MG-REQ-0377.8), and with [`LayoutError::Port`] when the parser cannot be reached or
/// the new text does not read back as the steps written (MG-REQ-0677.7).
pub fn edit_sql_steps(
    path: &str,
    text: &str,
    edit: &StepEdit,
    known: &KnownTables,
    parser: &dyn SqlParser,
) -> Result<String, LayoutError> {
    let model = Model {
        path,
        steps: read_sql_steps(path, text)?,
    };
    let steps = match edit {
        StepEdit::Edit { name, title, text } => model.edit(name, title.clone(), text, parser)?,
        StepEdit::Add { place } => {
            let after = model.place(place)?;
            let mut chained = Chained::read(model.steps, known, parser)?;
            chained.add(after);
            model_steps(path, chained)?
        }
        StepEdit::Rename { name, to } => {
            let index = model.renamed(name, to)?;
            let mut chained = Chained::read(model.steps, known, parser)?;
            chained.rename(index, to);
            model_steps(path, chained)?
        }
        StepEdit::Move { name, place } => {
            let (index, after) = (model.at(name)?, model.place(place)?);
            if after == Some(index) {
                return Err(model.refuse(StepEditRefusal::AfterItself(name.clone())));
            }
            let mut chained = Chained::read(model.steps, known, parser)?;
            chained.shift(index, after);
            model_steps(path, chained)?
        }
        StepEdit::Delete { name } => {
            let index = model.at(name)?;
            let mut chained = Chained::read(model.steps, known, parser)?;
            chained.delete(index);
            model_steps(path, chained)?
        }
    };
    finished(path, steps)
}

/// The steps `chained` ends with, for the model at `path`.
fn model_steps(path: &str, chained: Chained<'_>) -> Result<Vec<WrittenStep>, LayoutError> {
    chained.written()?.map_err(|why| refused(path, why))
}

/// The model an operation is on.
struct Model<'a> {
    path: &'a str,
    steps: Vec<WrittenStep>,
}

impl Model<'_> {
    fn refuse(&self, reason: StepEditRefusal) -> LayoutError {
        refused(self.path, reason)
    }

    /// The index of the step `name`.
    fn at(&self, name: &str) -> Result<usize, LayoutError> {
        self.steps
            .iter()
            .position(|step| step.name == name)
            .ok_or_else(|| self.refuse(StepEditRefusal::NoStep(name.to_owned())))
    }

    /// The index of the step before `place`, none for the first place.
    fn place(&self, place: &StepPlace) -> Result<Option<usize>, LayoutError> {
        match place {
            StepPlace::First => Ok(None),
            StepPlace::After(name) => self.at(name).map(Some),
        }
    }

    /// The index of the step `name`, which may be renamed `to`.
    fn renamed(&self, name: &str, to: &str) -> Result<usize, LayoutError> {
        let index = self.at(name)?;
        if to.is_empty() {
            Err(self.refuse(StepEditRefusal::EmptyName))
        } else if index + 1 == self.steps.len() {
            Err(self.refuse(StepEditRefusal::LastStep(name.to_owned())))
        } else {
            Ok(index)
        }
    }

    /// The steps with the title and the text of `name` replaced (MG-REQ-0377.8).
    fn edit(
        mut self,
        name: &str,
        title: Option<String>,
        text: &str,
        parser: &dyn SqlParser,
    ) -> Result<Vec<WrittenStep>, LayoutError> {
        let index = self.at(name)?;
        if let Some(problem) = one_query(self.path, text, &parse(text, parser)?) {
            return Err(LayoutError::Invalid(vec![problem]));
        }
        if let Some(step) = self.steps.get_mut(index) {
            step.title = title.filter(|title| !title.trim().is_empty());
            text.clone_into(&mut step.text);
            *step = stored(step.clone());
        }
        Ok(self.steps)
    }
}

/// The error of an operation on the model at `path` that cannot be done.
fn refused(path: &str, reason: StepEditRefusal) -> LayoutError {
    let error = StepEditError {
        path: path.to_owned(),
        reason,
    };
    LayoutError::Invalid(vec![error.into()])
}

/// The steps of the `.sql` model at `path` holding `text`, in order (MG-REQ-0671.1).
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying a [`StepEditError`] when they cannot be read.
pub fn read_sql_steps(path: &str, text: &str) -> Result<Vec<WrittenStep>, LayoutError> {
    let steps = locate(text).map_err(|why| {
        let why = match why {
            Unread::Recursive(_) => text!("project-starts-recursive"),
            Unread::Empty => text!("project-has-no-step"),
            Unread::Malformed => text!("project-no-list-of-queries"),
        };
        refused(path, StepEditRefusal::Unreadable(why))
    })?;
    Ok(steps.into_iter().map(|located| located.step).collect())
}

/// The text of the model at `path` with `steps`, read back before it is given
/// (MG-REQ-0677.7).
fn finished(path: &str, mut steps: Vec<WrittenStep>) -> Result<String, LayoutError> {
    let position = steps.len();
    if let Some(last) = steps.pop() {
        if !last.header.columns.is_empty() {
            return Err(refused(path, StepEditRefusal::ColumnsLast(last.name)));
        }
        steps.push(as_last(last, position));
    }
    canonical_sql(path, &steps)
}

/// The canonical text of `steps`, the steps of the model at `path`, once it reads back as the
/// same steps (MG-REQ-0677.7).
///
/// # Errors
///
/// Fails with [`LayoutError::Port`] when it does not.
pub fn canonical_sql(path: &str, steps: &[WrittenStep]) -> Result<String, LayoutError> {
    let text = write_sql_steps(steps);
    let back = locate(&text).unwrap_or_default();
    if back.len() == steps.len() && back.iter().zip(steps).all(|(b, step)| b.step == *step) {
        return Ok(text);
    }
    Err(LayoutError::Port(PortError::Failed(message!(
        "project-ports-steps",
        path
    ))))
}
