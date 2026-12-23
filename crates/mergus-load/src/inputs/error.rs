//! Why the inputs of a run could not be prepared.

use mergus_adapter_ducklake::Zone;
use mergus_plan::StepFailure;
use mergus_security::{PiiKeyError, SecretError};
use mergus_source::SourceProblem;

use crate::RawError;

/// The code of a plan that reads raw in a project without `[raw]` or `[ops]`
/// (MG-REQ-0704.2).
pub(crate) const NO_ZONE: &str = "MG-0709";

/// Why [`super::RunInputs`] could not be prepared; nothing was extracted.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum InputError {
    /// The plan reads a raw table or a seed, and `project.toml` declares no storage for
    /// this zone (MG-REQ-0704.2).
    #[error("the plan reads raw tables or seeds, and `project.toml` declares no `[{0}]`")]
    NoZone(Zone),
    /// The plan computes an intermediate with `materialize = true`, which lives in the raw
    /// store, and `project.toml` declares none (MG-REQ-0526).
    #[error(
        "model `{0}` has `materialize = true`, which stores it in raw, and `project.toml` declares \
         no `[raw]`"
    )]
    NoStore(String),
    /// The secret of a `cloud` catalog does not resolve.
    #[error(transparent)]
    Secret(SecretError),
    /// A `[pii]` decision pseudonymizes and the key `pii_key` is missing or too short
    /// (MG-REQ-1033.1).
    #[error(transparent)]
    PiiKey(PiiKeyError),
    /// A `[pii]` key names no declared table, or blocks or pseudonymizes a column Mergus
    /// needs or a source not copied into raw (MG-REQ-1031.1, MG-REQ-1031.4, MG-REQ-1031.5).
    #[error(transparent)]
    Pii(Box<SourceProblem>),
    /// The catalog of raw or ops cannot be opened.
    #[error(transparent)]
    Raw(RawError),
    /// A source cannot be attached or described.
    #[error("{0}")]
    Source(StepFailure),
}

impl InputError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); `None` for a failure whose
    /// crate gave none.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::NoZone(_) | Self::NoStore(_) => Some(NO_ZONE),
            Self::Secret(error) => Some(error.code()),
            Self::PiiKey(error) => Some(error.code()),
            Self::Pii(problem) => Some(problem.code()),
            Self::Raw(error) => error.code(),
            Self::Source(failure) => failure.code,
        }
    }
}
