//! Why stage 6 published nothing.

use std::fmt;

use mergus_catalog::{CatalogError, ChainError, PinError, TokenError};

use crate::StepFailure;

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
    /// A step given by the caller failed: the tests, the integrity checks, the summaries or
    /// the catalog documents.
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
    /// Stage 2 gave the model no level (MG-REQ-0911); nothing was done.
    #[error("internal error: the gold model `{model}` has no level")]
    NoLevel {
        /// The model.
        model: String,
    },
}

impl PublishError {
    /// The step that failed; `None` when no step started.
    #[must_use]
    pub fn step(&self) -> Option<PublicationStep> {
        match self {
            Self::Check { step, .. }
            | Self::Gold { step, .. }
            | Self::Chain { step, .. }
            | Self::Catalog { step, .. } => Some(*step),
            Self::Pin(_) | Self::Token(_) | Self::NoToken { .. } => Some(PublicationStep::Tokens),
            Self::NoLevel { .. } => None,
        }
    }

    /// The `MG-####` code of the error (MG-REQ-0008), when the crate that found it gives one.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Check { failure, .. } => failure.code,
            Self::Chain { source, .. } => source.code(),
            Self::Catalog { source, .. } => source.code(),
            Self::Gold { .. }
            | Self::Pin(_)
            | Self::Token(_)
            | Self::NoToken { .. }
            | Self::NoLevel { .. } => None,
        }
    }
}
