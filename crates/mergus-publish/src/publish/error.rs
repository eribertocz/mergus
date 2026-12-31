//! Why stage 6 published nothing.

use mergus_contracts::{Text, Told, displayed, text};

use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::store_code;
use mergus_catalog::{CatalogError, ChainError, DocumentError, PinError, TokenError};
use mergus_plan::{GateError, StepFailure};
use mergus_ports::PortError;

/// The code of an internal error: a runtime invariant that does not hold, or a catalog
/// document Mergus built that does not match Menura's schema (MG-1304).
const INTERNAL: &str = "MG-1304";

/// The code of a store that cannot be opened, read or written: exit code 3, retryable
/// (MG-REQ-0905.1).
pub const GOLD_STORAGE: &str = "MG-0902";

/// The code of a candidate column whose type the gold adapter does not store exactly: exit
/// code 1 (MG-REQ-0905.3).
pub const UNSTORABLE_TYPE: &str = "MG-0903";

/// The eight steps of stage 6, in their order (MG-REQ-0901).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PublicationStep {
    /// 1. Run the tests of every candidate, then the schema gate.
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

impl Told for PublicationStep {
    fn text(&self) -> Text {
        match self {
            Self::Tests => text!("publish-step-tests"),
            Self::Commit => text!("publish-step-commit"),
            Self::Integrity => text!("publish-step-integrity"),
            Self::Summaries => text!("publish-step-summaries"),
            Self::Tokens => text!("publish-step-tokens"),
            Self::Documents => text!("publish-step-documents"),
            Self::Manifest => text!("publish-step-manifest"),
            Self::Pointer => text!("publish-step-pointer"),
        }
    }
}

displayed!(PublicationStep);

/// Why stage 6 stopped. The pointer did not move: the run published nothing (MG-REQ-0902).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PublishError {
    /// A step given by the caller failed: the tests, the integrity checks or the catalog
    /// documents.
    Check {
        /// The step.
        step: PublicationStep,
        /// What failed.
        failure: StepFailure,
    },
    /// The schema gate blocks in step 1 (MG-REQ-0232, MG-REQ-0720.2): every `MG-0209`
    /// error; nothing was committed.
    SchemaGate(Vec<GateError>),
    /// The run lost its publisher lease before the pointer moved (MG-REQ-0734.6).
    Lease(Box<crate::LeaseError>),
    /// The PII checks of the models that are not resolved block in step 1 (MG-REQ-1035.7,
    /// MG-REQ-1036.2): every `MG-1012` and `MG-1010` error; nothing was committed.
    Pii(Vec<StepFailure>),
    /// The gold adapter failed (MG-REQ-0905.1).
    Gold {
        /// The step.
        step: PublicationStep,
        /// The store.
        location: String,
        /// What stage 6 asked of it.
        operation: Text,
        /// What the adapter reported.
        source: Box<AdapterError>,
    },
    /// A file or a DuckDB session of stage 6 outside the adapter failed: the data directory
    /// of the gold, or a scratch file (MG-REQ-0905.1, MG-REQ-0905.2).
    Storage {
        /// The step.
        step: PublicationStep,
        /// The store.
        location: String,
        /// What stage 6 asked of it.
        operation: Text,
        /// What the port reported.
        source: Box<PortError>,
    },
    /// A candidate has a column whose type the gold adapter does not store exactly; nothing
    /// was tested or committed (MG-REQ-0905.3).
    UnstorableType {
        /// The model.
        model: String,
        /// The column.
        column: String,
        /// Its Arrow type.
        data_type: String,
    },
    /// A pin recipe or the catalogs of the tables were refused.
    Pin(#[from] PinError),
    /// A data token cannot be given.
    Token(#[from] TokenError),
    /// A table this run did not write has no data token in the previous manifest.
    NoToken {
        /// The logical name of the table.
        table: String,
    },
    /// The manifest cannot be sealed, or the previous one cannot be read.
    Chain {
        /// The step.
        step: PublicationStep,
        /// The error of the chain.
        source: ChainError,
    },
    /// The catalog store failed or another publication moved the pointer first.
    Catalog {
        /// The step.
        step: PublicationStep,
        /// The error of the store.
        source: CatalogError,
    },
    /// A runtime invariant does not hold (`architecture/invariants.md`): the manifest is not
    /// complete, so the publication stopped before it was written (MG-REQ-0140).
    Invariant {
        /// The invariant, such as `INV-01`.
        invariant: &'static str,
        /// What breaks it.
        reason: Text,
    },
    /// A catalog document of the publication does not match the vendored JSON Schema of the
    /// pinned Menura release (MG-REQ-0210.1), so it was not written.
    InvalidDocument {
        /// Why the document does not match.
        reason: Text,
    },
    /// The `catalog_state` breaks a CAT-8 rule Mergus checks itself (MG-REQ-0210.3), a defect
    /// of Mergus; nothing was written.
    StateRule(DocumentError),
    /// Stage 2 gave the model no level (MG-REQ-0911); nothing was done.
    NoLevel {
        /// The model.
        model: String,
    },
}

impl PublishError {
    /// The error of the gold adapter at `location`, asked to `operation` at `step`.
    pub(crate) fn gold(
        location: &str,
        step: PublicationStep,
        operation: Text,
    ) -> impl FnOnce(AdapterError) -> Self {
        move |source| Self::Gold {
            step,
            location: location.to_owned(),
            operation,
            source: Box::new(source),
        }
    }

    /// The error of a port of the gold at `location`, asked to `operation` at `step`.
    pub(crate) fn storage(
        location: &str,
        step: PublicationStep,
        operation: Text,
    ) -> impl FnOnce(PortError) -> Self {
        move |source| Self::Storage {
            step,
            location: location.to_owned(),
            operation,
            source: Box::new(source),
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
            Self::SchemaGate(_) | Self::Pii(_) => Some(PublicationStep::Tests),
            Self::Check { step, .. }
            | Self::Gold { step, .. }
            | Self::Storage { step, .. }
            | Self::Chain { step, .. }
            | Self::Catalog { step, .. } => Some(*step),
            Self::Lease(_) => Some(PublicationStep::Pointer),
            Self::Pin(_) | Self::Token(_) | Self::NoToken { .. } => Some(PublicationStep::Tokens),
            Self::Invariant { .. } => Some(PublicationStep::Manifest),
            Self::InvalidDocument { .. } | Self::StateRule(_) => Some(PublicationStep::Documents),
            Self::NoLevel { .. } | Self::UnstorableType { .. } => None,
        }
    }

    /// The rule of Pauta that a blocking check breaks (MG-REQ-0600.4).
    #[must_use]
    pub fn rule(&self) -> Option<&str> {
        match self {
            Self::Check { failure, .. } => failure.rule.as_deref(),
            _ => None,
        }
    }

    /// The `MG-####` code of the error (MG-REQ-0008, MG-REQ-0905). A failure of a step the
    /// caller gives without a code, a broken invariant and a document Mergus built wrong are
    /// defects of Mergus (MG-1304); every other failure has its own code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Check { failure, .. } => failure.code.unwrap_or(INTERNAL),
            Self::SchemaGate(_) => crate::SCHEMA_GATE_BLOCKED,
            Self::Lease(error) => error.code().unwrap_or(GOLD_STORAGE),
            Self::Pii(failures) => failures
                .first()
                .and_then(|failure| failure.code)
                .unwrap_or(INTERNAL),
            Self::Gold { source, .. } => store_code(source).unwrap_or(GOLD_STORAGE),
            Self::Storage { .. } => GOLD_STORAGE,
            Self::UnstorableType { .. } => UNSTORABLE_TYPE,
            Self::Chain { source, .. } => chain_code(source),
            Self::StateRule(source) => source.code().unwrap_or(INTERNAL),
            Self::Catalog { source, .. } => catalog_code(source),
            Self::Invariant { .. }
            | Self::InvalidDocument { .. }
            | Self::Pin(_)
            | Self::Token(_)
            | Self::NoToken { .. }
            | Self::NoLevel { .. } => INTERNAL,
        }
    }
}

impl Told for PublishError {
    // size: one table: the message of each error
    fn text(&self) -> Text {
        match self {
            Self::Check { step, failure } => text!(
                "publish-check",
                step = step.text(),
                failure = failure.text()
            ),
            Self::SchemaGate(error) => text!(
                "publish-schema-gate",
                errors = error.iter().map(Told::text).collect::<Vec<_>>()
            ),
            Self::Lease(error) => text!("publish-lease", error),
            Self::Pii(detail) => text!(
                "publish-pii",
                failures = detail.iter().map(Told::text).collect::<Vec<_>>()
            ),
            Self::Gold {
                step,
                location,
                operation,
                source,
            } => text!(
                "publish-gold",
                step = step.text(),
                location,
                operation,
                source
            ),
            Self::Storage {
                step,
                location,
                operation,
                source,
            } => text!(
                "publish-storage",
                step = step.text(),
                location,
                operation,
                source = source.text::<Text, _>()
            ),
            Self::UnstorableType {
                model,
                column,
                data_type,
            } => text!("publish-unstorable-type", column, model, data_type),
            Self::Pin(error) => text!("publish-pin", error),
            Self::Token(error) => text!("publish-token", error),
            Self::NoToken { table } => text!("publish-no-token", table),
            Self::Chain { step, source } => text!("publish-chain", step = step.text(), source),
            Self::Catalog { step, source } => {
                text!("publish-catalog", step = step.text(), source)
            }
            Self::Invariant { invariant, reason } => text!("publish-invariant", invariant, reason),
            Self::InvalidDocument { reason } => text!("publish-invalid-document", reason),
            Self::StateRule(error) => text!("publish-state-rule", error),
            Self::NoLevel { model } => text!("publish-no-level", model),
        }
    }
}

displayed!(PublishError);

/// The code of a failure of the catalog store: its own, else [`GOLD_STORAGE`] for a file of
/// the catalog that cannot be read or written, else a defect of Mergus.
fn catalog_code(error: &CatalogError) -> &'static str {
    error.code().unwrap_or(match error {
        CatalogError::Port { .. } | CatalogError::NotFound { .. } => GOLD_STORAGE,
        _ => INTERNAL,
    })
}

/// The code of a failure of the manifest chain: its own, else that of its store, else a
/// defect of Mergus.
fn chain_code(error: &ChainError) -> &'static str {
    match error {
        ChainError::Store(store) => catalog_code(store),
        _ => error.code().unwrap_or(INTERNAL),
    }
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Text;

    use super::{PublicationStep, PublishError, StepFailure};

    /// MG-REQ-0600.4: a test that blocks says the rule that the table breaks.
    #[test]
    fn mg_req_0600_4_a_failed_check_says_its_rule() {
        let of = |rule: Option<&str>| PublishError::Check {
            step: PublicationStep::Tests,
            failure: StepFailure {
                rule: rule.map(str::to_owned),
                name: "gold.a".to_owned(),
                code: None,
                message: Text::verbatim("one"),
            },
        };
        assert_eq!(of(Some("T207")).rule(), Some("T207"));
        assert_eq!(of(None).rule(), None);
        let model = "gold.a".to_owned();
        assert_eq!(PublishError::NoLevel { model }.rule(), None);
    }
}
