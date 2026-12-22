//! The step operations that cannot be done (MG-REQ-0377.8).

/// Why a step operation wrote nothing. The path is relative to the project root, separated by
/// `/`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{path}`: {reason}; nothing was written")]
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
    #[error("the steps of a `.py` model are edited in its text; save it with `save_python_model`")]
    Python,
    /// The model to save is a `.sql` file (MG-REQ-0377.7).
    #[error("a `.sql` model is edited step by step, not saved as a text")]
    Sql,
    /// The project has no such model.
    #[error("the project has no model `{0}`")]
    NoModel(String),
    /// The model has no such step.
    #[error("the model has no step `{0}`")]
    NoStep(String),
    /// The place of a step to move is after itself.
    #[error("step `{0}` cannot be placed after itself")]
    AfterItself(String),
    /// The new name of a step is empty.
    #[error("the name of a step cannot be empty")]
    EmptyName,
    /// The step to rename is the last one, whose name is not written (MG-REQ-0672.2).
    #[error("the last step is always `{0}`; rename the model to rename its result")]
    LastStep(String),
    /// The step to place last has a column list, which the last step cannot write.
    #[error("step `{0}` has a column list, so it cannot be the last step")]
    ColumnsLast(String),
    /// A step has a table or an alias of its own that hides a name the operation writes in it,
    /// so the step would read another table (MG-REQ-0377.3).
    #[error(
        "step `{step}` would read another table: a table or an alias inside it hides `{name}`; \
         give one of the two another name"
    )]
    Hidden {
        /// The step.
        step: String,
        /// The hidden name.
        name: String,
    },
    /// The steps of the file cannot be read.
    #[error("the steps of the file cannot be read: {0}")]
    Unreadable(String),
}

impl StepEditError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-0637"
    }
}
