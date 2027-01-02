//! Why the inputs of a run could not be prepared.

use mergus_contracts::{Text, Told, displayed};
use mergus_plan::StepFailure;
use mergus_security::{PiiKeyError, SecretError};
use mergus_source::SourceProblem;

use crate::RawError;

/// Why [`super::RunInputs`] could not be prepared; nothing was extracted.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum InputError {
    /// The secret of a catalog in PostgreSQL does not resolve.
    Secret(SecretError),
    /// A `[pii]` decision pseudonymizes and the key `pii_key` is missing or too short
    /// (MG-REQ-1033.1).
    PiiKey(PiiKeyError),
    /// A `[pii]` key names no declared table, or blocks or pseudonymizes a column Mergus
    /// needs or a source not copied into raw (MG-REQ-1031.1, MG-REQ-1031.4, MG-REQ-1031.5).
    Pii(Box<SourceProblem>),
    /// The store cannot be opened.
    Raw(RawError),
    /// A source cannot be attached or described.
    Source(StepFailure),
}

impl InputError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); `None` for a failure whose
    /// crate gave none.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Secret(error) => Some(error.code()),
            Self::PiiKey(error) => Some(error.code()),
            Self::Pii(problem) => Some(problem.code()),
            Self::Raw(error) => error.code(),
            Self::Source(failure) => failure.code,
        }
    }
}

impl Told for InputError {
    fn text(&self) -> Text {
        match self {
            Self::Secret(error) => error.text(),
            Self::PiiKey(error) => error.text(),
            Self::Pii(error) => error.text(),
            Self::Raw(error) => error.text(),
            Self::Source(failure) => failure.text(),
        }
    }
}

displayed!(InputError);
