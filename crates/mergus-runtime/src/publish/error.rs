//! Why stage 6 published nothing.

use std::fmt;

use mergus_adapter::AdapterError;
use mergus_catalog::{CatalogError, ChainError, DocumentError, PinError, TokenError};

use crate::StepFailure;

/// The code of an internal error: a runtime invariant that does not hold, or a catalog
/// document Mergus built that does not match Menura's schema (MG-1304).
const INTERNAL: &str = "MG-1304";

/// The eight steps of stage 6, in their order (MG-REQ-0901).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PublicationStep {
    /// 1. Run the tests of every candidate.
    Tests,
    /// 2. Commit the candidates to gold and get the data version.
    Commit,
    /// 3. Run Menura's integrity checks on that version.
    Integrity,
    /// 4. Build and commit the summary tables.
    Summaries,
    /// 5. Compute the tokens that changed.
    Tokens,
    /// 6. Write `catalog_schema` if it changed, then `catalog_state`.
    Documents,
    /// 7. Write the manifest.
    Manifest,
    /// 8. Move the environment pointer by compare-and-swap.
    Pointer,
}

impl fmt::Display for PublicationStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Tests => "tests",
            Self::Commit => "commit",
            Self::Integrity => "integrity checks",
            Self::Summaries => "summaries",
            Self::Tokens => "tokens",
            Self::Documents => "catalog documents",
            Self::Manifest => "manifest",
            Self::Pointer => "pointer",
        })
    }
}

/// Why stage 6 stopped. The pointer did not move: the run published nothing (MG-REQ-0902).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PublishError {
    /// A step given by the caller failed: the tests, the integrity checks or the catalog
    /// documents.
    #[error("publication stopped at the {step}: {failure}")]
    Check {
        /// The step.
        step: PublicationStep,
        /// What failed.
        failure: StepFailure,
    },
    /// The gold adapter failed.
    #[error("publication stopped at the {step}: gold failed: {message}")]
    Gold {
        /// The step.
        step: PublicationStep,
        /// What the adapter reported.
        message: String,
    },
    /// A pin recipe or the catalogs of the tables were refused.
    #[error("publication stopped at the tokens: {0}")]
    Pin(#[from] PinError),
    /// A data token cannot be given.
    #[error("publication stopped at the tokens: {0}")]
    Token(#[from] TokenError),
    /// A table this run did not write has no data token in the previous manifest.
    #[error(
        "publication stopped at the tokens: `{table}` was not written and has no previous token"
    )]
    NoToken {
        /// The logical name of the table.
        table: String,
    },
    /// The manifest cannot be sealed, or the previous one cannot be read.
    #[error("publication stopped at the {step}: {source}")]
    Chain {
        /// The step.
        step: PublicationStep,
        /// The error of the chain.
        source: ChainError,
    },
    /// The catalog store failed or another publication moved the pointer first.
    #[error("publication stopped at the {step}: {source}")]
    Catalog {
        /// The step.
        step: PublicationStep,
        /// The error of the store.
        source: CatalogError,
    },
    /// A runtime invariant does not hold (`architecture/invariants.md`): the manifest is not
    /// complete, so the publication stopped before it was written (MG-REQ-0140).
    #[error("internal error: {invariant} does not hold: {reason}; nothing was published")]
    Invariant {
        /// The invariant, such as `INV-01`.
        invariant: &'static str,
        /// What breaks it.
        reason: String,
    },
    /// A catalog document of the publication does not match the vendored JSON Schema of the
    /// pinned Menura release (MG-REQ-0210.1), so it was not written.
    #[error("internal error: {reason}; nothing was published")]
    InvalidDocument {
        /// Why the document does not match.
        reason: String,
    },
    /// The `catalog_state` breaks a CAT-8 rule Mergus checks itself (MG-REQ-0210.3), a defect
    /// of Mergus; nothing was written.
    #[error("internal error: {0}; nothing was published")]
    StateRule(DocumentError),
    /// Stage 2 gave the model no level (MG-REQ-0911); nothing was done.
    #[error("internal error: the gold model `{model}` has no level")]
    NoLevel {
        /// The model.
        model: String,
    },
}

impl PublishError {
    /// The error of the gold storage at `step`.
    pub(crate) fn gold(step: PublicationStep) -> impl Fn(AdapterError) -> Self {
        move |error| Self::Gold {
            step,
            message: error.to_string(),
        }
    }

    /// The error of the catalog store at `step`.
    pub(crate) fn catalog(step: PublicationStep) -> impl Fn(CatalogError) -> Self {
        move |source| Self::Catalog { step, source }
    }

    /// The error of the manifest chain at `step`.
    pub(crate) fn chain(step: PublicationStep) -> impl Fn(ChainError) -> Self {
        move |source| Self::Chain { step, source }
    }

    /// The failure of the caller's `step`.
    pub(crate) fn check(step: PublicationStep) -> impl Fn(StepFailure) -> Self {
        move |failure| Self::Check { step, failure }
    }

    /// The step that failed; `None` when no step started.
    #[must_use]
    pub fn step(&self) -> Option<PublicationStep> {
        match self {
            Self::Check { step, .. }
            | Self::Gold { step, .. }
            | Self::Chain { step, .. }
            | Self::Catalog { step, .. } => Some(*step),
            Self::Pin(_) | Self::Token(_) | Self::NoToken { .. } => Some(PublicationStep::Tokens),
            Self::Invariant { .. } => Some(PublicationStep::Manifest),
            Self::InvalidDocument { .. } | Self::StateRule(_) => Some(PublicationStep::Documents),
            Self::NoLevel { .. } => None,
        }
    }

    /// The `MG-####` code of the error (MG-REQ-0008), when the crate that found it gives one.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Check { failure, .. } => failure.code,
            Self::Chain { source, .. } => source.code(),
            Self::StateRule(source) => source.code(),
            Self::Catalog { source, .. } => source.code(),
            Self::Invariant { .. } | Self::InvalidDocument { .. } => Some(INTERNAL),
            Self::Gold { .. }
            | Self::Pin(_)
            | Self::Token(_)
            | Self::NoToken { .. }
            | Self::NoLevel { .. } => None,
        }
    }
}
