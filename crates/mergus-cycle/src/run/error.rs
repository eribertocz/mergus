//! Why a run cycle failed.

use std::path::Path;

use mergus_contracts::{Diagnostic, Text, Told, displayed, text};
use mergus_plan::StepFailure;
use mergus_ports::PortError;

use super::{LimitStop, ModelTimeStop};
use crate::CycleError;

/// Why stages 1 to 5 of a run, or the cleanup of its work zone, failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RunError {
    /// The run's scratch directory could not be created, written or removed (MG-REQ-0503).
    Scratch {
        /// The path, relative to the project root when it lies inside it.
        path: String,
        /// What the file system reported.
        message: Text,
    },
    /// A candidate could not be read, written, renamed or removed (MG-REQ-0705,
    /// MG-REQ-0707).
    Work {
        /// The path, relative to the project root when it lies inside it.
        path: String,
        /// What the file system reported.
        message: Text,
    },
    /// An extraction failed, so no segment ran (MG-REQ-0704).
    Extraction(StepFailure),
    /// The snapshot of raw could not be taken after the extractions, so no segment ran
    /// (MG-REQ-0704).
    RawSnapshot(StepFailure),
    /// A step failed; steps already running were let finish and no other one started.
    Step(StepFailure),
    /// A limit stopped the run before it was exceeded (MG-REQ-0718.3).
    Limit(LimitStop),
    /// A model's `wall_time` stopped its step and the run (MG-REQ-0739.2).
    ModelTime(ModelTimeStop),
    /// The plan computes a model the caller gave no work for.
    NoWork(String),
    /// The work of a step panicked.
    Panicked(String),
    /// The run id is not one plain path component.
    RunId(String),
    /// A computed step reads a step of the plan that never finished, though none failed.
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
            .map(|code| Diagnostic::of_code(code, self.text()))
            .ok_or_else(|| CycleError::Internal(self.text()))
    }

    /// The [`RunError::Work`] of `error` at `path`, shown relative to `root`.
    pub(crate) fn work(root: &Path, path: &Path, error: &PortError) -> Self {
        Self::Work {
            path: shown(root, path),
            message: error.text(),
        }
    }

    /// The [`RunError::Scratch`] of `error` at `path`, shown relative to `root`.
    pub(crate) fn scratch(root: &Path, path: &Path, error: &PortError) -> Self {
        Self::Scratch {
            path: shown(root, path),
            message: error.text(),
        }
    }
}

impl Told for RunError {
    fn text(&self) -> Text {
        match self {
            Self::Scratch { path, message } => text!("cycle-scratch", path, message),
            Self::Work { path, message } => text!("cycle-work", path, message),
            Self::Extraction(detail) => text!("cycle-extraction", detail),
            Self::RawSnapshot(detail) => text!("cycle-raw-snapshot", detail),
            Self::Step(detail) => text!("cycle-step", detail),
            Self::Limit(detail) => detail.text(),
            Self::ModelTime(detail) => detail.text(),
            Self::NoWork(detail) => text!("cycle-no-work", detail),
            Self::Panicked(detail) => text!("cycle-panicked", detail),
            Self::RunId(detail) => text!("cycle-run-id", detail),
            Self::Unordered(detail) => text!("cycle-unordered", detail),
        }
    }
}

displayed!(RunError);

/// `path` relative to `root` when it lies inside it, separated by `/`.
fn shown(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}
