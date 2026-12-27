//! The failures of a Polars model.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;

/// Why a Polars model did not plan or run to its end.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PolarsError {
    /// The step raised an exception, returned something that is not a LazyFrame, or raised
    /// an exception while its result was collected (MG-REQ-0679.5).
    StepFailed {
        /// The model.
        model: String,
        /// The step: the function of the model's file.
        step: String,
        /// What went wrong.
        failure: StepFailure,
    },
    /// The model file did not load: importing it raised an exception, or it has no function
    /// named after a step (MG-REQ-0679.5).
    LoadFailed {
        /// The model.
        model: String,
        /// The model file.
        file: String,
        /// The exception's type.
        kind: String,
        /// The exception's message.
        message: String,
    },
    /// The Python child cannot import `polars` (MG-REQ-0681).
    PolarsMissing {
        /// The model.
        model: String,
        /// The step.
        step: String,
        /// The type of the exception the import raised, usually `ImportError`.
        kind: String,
        /// Its message.
        message: String,
    },
    /// A model name is not one plain path component, so the model's directory would
    /// not be inside the run's work directory. The plan never gives such a name.
    InvalidName {
        /// The model name.
        name: String,
    },
    /// The Python child stopped without saying how its model went, for example because the
    /// interpreter crashed, or said something Mergus does not understand.
    Child {
        /// The model.
        model: String,
        /// Its exit code and what it wrote to standard error, or what it said wrong.
        reason: Text,
    },
    /// The run's cancel token was set: the model's child was killed, or never started, and
    /// its directory was deleted (MG-REQ-0708). The run ends with exit code 7.
    Cancelled,
    /// The interpreter or the file system failed.
    Port(#[from] PortError),
}

/// How a step failed (MG-REQ-0679.5).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StepFailure {
    /// It raised an exception in the call or while its result was collected, of the type `kind` with the message `message`.
    Exception {
        /// The exception's type.
        kind: String,
        /// The exception's message.
        message: String,
    },
    /// It returned a value of the type `returned`, not a LazyFrame.
    NotLazyFrame {
        /// The type of the returned value.
        returned: String,
    },
}

impl Told for StepFailure {
    fn text(&self) -> Text {
        match self {
            Self::Exception { kind, message } => text!("engine-polars-exception", kind, message),
            Self::NotLazyFrame { returned } => text!("engine-polars-not-lazy-frame", returned),
        }
    }
}

displayed!(StepFailure);

impl PolarsError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); that of a port failure is
    /// the one of its port error. `None` for a child that stopped
    /// without a report, for a name the plan never gives, and for a cancellation, which is not a failure.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::StepFailed { .. } => Some("MG-0627"),
            Self::LoadFailed { .. } => Some("MG-0628"),
            Self::PolarsMissing { .. } => Some("MG-0629"),
            Self::Port(error) => error.code(),
            Self::Child { .. } | Self::InvalidName { .. } | Self::Cancelled => None,
        }
    }
}

impl Told for PolarsError {
    fn text(&self) -> Text {
        match self {
            Self::StepFailed {
                model,
                step,
                failure,
            } => text!(
                "engine-polars-step-failed",
                model,
                step,
                failure = failure.to_string()
            ),
            Self::LoadFailed {
                model,
                file,
                kind,
                message,
            } => text!("engine-polars-load-failed", model, file, kind, message),
            Self::PolarsMissing {
                model,
                step,
                kind,
                message,
            } => text!("engine-polars-polars-missing", model, step, kind, message),
            Self::InvalidName { name } => text!("engine-polars-invalid-name", name),
            Self::Child { model, reason } => text!("engine-polars-child", model, reason),
            Self::Cancelled => text!("engine-polars-cancelled"),
            Self::Port(error) => error.text(),
        }
    }
}

displayed!(PolarsError);
