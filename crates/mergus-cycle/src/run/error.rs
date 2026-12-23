//! Why a run cycle failed.

use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_plan::StepFailure;
use mergus_ports::PortError;

use super::{LimitStop, ModelTimeStop};
use crate::CycleError;

/// Why stages 1 to 5 of a run, or the cleanup of its work zone, failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RunError {
    /// The run's scratch directory could not be created, written or removed (MG-REQ-0503).
    #[error("the scratch directory cannot be used at `{path}`: {message}")]
    Scratch {
        /// The path, relative to the project root when it lies inside it.
        path: String,
        /// What the file system reported.
        message: String,
    },
    /// A candidate could not be read, written, renamed or removed (MG-REQ-0705,
    /// MG-REQ-0707).
    #[error("a candidate cannot be used at `{path}`: {message}")]
    Work {
        /// The path, relative to the project root when it lies inside it.
        path: String,
        /// What the file system reported.
        message: String,
    },
    /// An extraction failed, so no segment ran (MG-REQ-0704).
    #[error("extraction failed: {0}")]
    Extraction(StepFailure),
    /// The snapshot of raw could not be taken after the extractions, so no segment ran
    /// (MG-REQ-0704).
    #[error("the snapshot of raw cannot be read: {0}")]
    RawSnapshot(StepFailure),
    /// A step failed; steps already running were let finish and no other one started.
    #[error("step failed: {0}")]
    Step(StepFailure),
    /// A limit stopped the run before it was exceeded (MG-REQ-0718.3).
    #[error("{0}")]
    Limit(LimitStop),
    /// A model's `wall_time` stopped its step and the run (MG-REQ-0739.2).
    #[error("{0}")]
    ModelTime(ModelTimeStop),
    /// The plan computes a model the caller gave no work for.
    #[error("internal error: the plan computes `{0}`, but no work was given for it")]
    NoWork(String),
    /// The work of a step panicked.
    #[error("internal error: the step of `{0}` panicked")]
    Panicked(String),
    /// The run id is not one plain path component.
    #[error("internal error: the run id `{0}` is not one plain path component")]
    RunId(String),
    /// A computed step reads a step of the plan that never finished, though none failed.
    #[error("internal error: the step of `{0}` reads a step that never finished")]
    Unordered(String),
}

impl RunError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); `None` for an internal error
    /// and for a failure whose crate gave none.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Scratch { .. } => Some("MG-0508"),
            Self::Work { .. } => Some("MG-0704"),
            Self::Limit(_) => Some("MG-0705"),
            Self::ModelTime(_) => Some("MG-0715"),
            Self::Extraction(failure) | Self::RawSnapshot(failure) | Self::Step(failure) => {
                failure.code
            }
            Self::NoWork(_) | Self::Unordered(_) | Self::Panicked(_) | Self::RunId(_) => None,
        }
    }

    /// Its diagnostic.
    ///
    /// # Errors
    ///
    /// Gives a [`CycleError::Internal`] for an error without a code: a defect of Mergus.
    pub fn diagnostic(&self) -> Result<Diagnostic, CycleError> {
        self.code()
            .map(|code| Diagnostic::of_code(code, self.to_string()))
            .ok_or_else(|| CycleError::Internal(self.to_string()))
    }

    /// The [`RunError::Work`] of `error` at `path`, shown relative to `root`.
    pub(crate) fn work(root: &Path, path: &Path, error: &PortError) -> Self {
        Self::Work {
            path: shown(root, path),
            message: error.to_string(),
        }
    }

    /// The [`RunError::Scratch`] of `error` at `path`, shown relative to `root`.
    pub(crate) fn scratch(root: &Path, path: &Path, error: &PortError) -> Self {
        Self::Scratch {
            path: shown(root, path),
            message: error.to_string(),
        }
    }
}

/// `path` relative to `root` when it lies inside it, separated by `/`.
fn shown(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}
