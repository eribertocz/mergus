//! The step operations that cannot be done (MG-REQ-0377.8).

use mergus_contracts::{Text, Told, displayed, text};

/// Why a step operation wrote nothing. The path is relative to the project root, separated by
/// `/`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct StepEditError {
    /// The path of the model.
    pub path: String,
    /// Why the operation cannot be done.
    pub reason: StepEditRefusal,
}

/// The reasons of [`StepEditError`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StepEditRefusal {
    /// The model is a `.py` file (MG-REQ-0377.7).
    Python,
    /// The model to save is a `.sql` file (MG-REQ-0377.7).
    Sql,
    /// The project has no such model.
    NoModel(String),
    /// The model has no such step.
    NoStep(String),
    /// The place of a step to move is after itself.
    AfterItself(String),
    /// The new name of a step is empty.
    EmptyName,
    /// The step to rename is the last one, whose name is not written (MG-REQ-0672.2).
    LastStep(String),
    /// The step to place last has a column list, which the last step cannot write.
    ColumnsLast(String),
    /// A step has a table or an alias of its own that hides a name the operation writes in it,
    /// so the step would read another table (MG-REQ-0377.3).
    Hidden {
        /// The step.
        step: String,
        /// The hidden name.
        name: String,
    },
    /// The steps of the file cannot be read.
    Unreadable(Text),
}

impl Told for StepEditRefusal {
    fn text(&self) -> Text {
        match self {
            Self::Python => text!("project-python"),
            Self::Sql => text!("project-sql"),
            Self::NoModel(detail) => text!("project-no-model", detail),
            Self::NoStep(detail) => text!("project-no-step", detail),
            Self::AfterItself(detail) => text!("project-after-itself", detail),
            Self::EmptyName => text!("project-empty-name"),
            Self::LastStep(detail) => text!("project-last-step", detail),
            Self::ColumnsLast(detail) => text!("project-columns-last", detail),
            Self::Hidden { step, name } => text!("project-hidden", step, name),
            Self::Unreadable(detail) => text!("project-unreadable", detail),
        }
    }
}

displayed!(StepEditRefusal);

impl StepEditError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-0637"
    }
}

impl Told for StepEditError {
    fn text(&self) -> Text {
        text!(
            "project-step-edit-error",
            path = &self.path,
            reason = self.reason.to_string()
        )
    }
}

displayed!(StepEditError);
