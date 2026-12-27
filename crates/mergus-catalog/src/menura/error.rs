//! Why a catalog document cannot be built or published.

use mergus_contracts::{Text, Told, displayed, text};

/// The code of a state whose relations do not match the live tables of the manifest
/// (MG-REQ-0219).
const LIVE_MISMATCH: &str = "MG-0208";

/// The code of a state that breaks a CAT-8 rule Mergus checks itself (MG-REQ-0210.3).
const STATE_RULE: &str = "MG-0211";

/// Why a `catalog_schema` or `catalog_state` cannot be built, or fails its check before
/// publication. [`DocumentError::code`] gives the codes of the checks of MG-REQ-0219 and
/// MG-REQ-0210.3; the others are errors of the caller, which reports them with its own code.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    /// The `origin` of a document is not ASCII (MG-REQ-0211).
    NonAsciiOrigin {
        /// The origin.
        origin: String,
    },
    /// The `snapshot` of a document is empty (MG-REQ-0211).
    EmptySnapshot,
    /// A Menura document has no string member that holds the hash to copy (MG-REQ-0214).
    MissingHash {
        /// The member.
        field: String,
    },
    /// A changed period would keep its token (MG-REQ-0213).
    TokenReused {
        /// The period.
        period: String,
    },
    /// A period with rows has no token and is not marked as changed (MG-REQ-0213).
    UnversionedPeriod {
        /// The period.
        period: String,
    },
    /// A table that is not live has no `row_count`, or, unpartitioned, no `data_token`
    /// (MG-REQ-0218.1).
    MissingToken {
        /// The relation.
        relation: String,
    },
    /// The `data_token` of a partitioned table changed without a period token changing, or
    /// the other way round (MG-REQ-0218.2).
    DataTokenMismatch {
        /// The relation.
        relation: String,
    },
    /// A relation of the schema is listed in the state although its table is `live`, or is
    /// missing from the state although its table is not (MG-REQ-0219).
    LiveMismatch {
        /// The relation.
        relation: String,
        /// Whether its table is `live` in the manifest.
        live: bool,
    },
    /// A summary withdrawn from the state (MG-REQ-0237.10) is listed in it (MG-REQ-0219.3).
    WithdrawnListed {
        /// The relation.
        relation: String,
    },
    /// A relation of the schema has no manifest table whose `name` is its `source`
    /// (MG-REQ-0219.1).
    UnknownRelation {
        /// The relation.
        relation: String,
    },
    /// No vendored schema of the pinned Menura release has the document's `contract` and
    /// `contract_version` (MG-REQ-0210).
    UnknownContract {
        /// The `contract` of the document, empty when it has none.
        contract: String,
        /// Its `contract_version`, empty when it has none.
        version: String,
    },
    /// The document does not match the vendored schema of its contract (MG-REQ-0210.1).
    SchemaViolation {
        /// The contract of the document.
        contract: String,
        /// The JSON pointer of the first place that does not match.
        pointer: String,
        /// What does not match.
        message: Text,
    },
    /// The `catalog_state` breaks a CAT-8 rule that Mergus checks itself against the schema it
    /// names (MG-REQ-0210.3).
    StateRule {
        /// The relation, by its `source`.
        relation: String,
        /// The rule, such as `CAT-8.6`.
        rule: &'static str,
        /// How it is broken.
        reason: Text,
    },
    /// The vendored schema of a contract cannot be used (MG-REQ-0210.1).
    VendoredSchema {
        /// The contract.
        contract: String,
        /// Why.
        reason: Text,
    },
}

impl DocumentError {
    /// Returns the `MG-####` code of the error: `MG-0208` for the check of MG-REQ-0219,
    /// `MG-0211` for that of MG-REQ-0210.3, `None` for the others.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::LiveMismatch { .. }
            | Self::WithdrawnListed { .. }
            | Self::UnknownRelation { .. } => Some(LIVE_MISMATCH),
            Self::StateRule { .. } => Some(STATE_RULE),
            Self::NonAsciiOrigin { .. }
            | Self::EmptySnapshot
            | Self::MissingHash { .. }
            | Self::TokenReused { .. }
            | Self::UnversionedPeriod { .. }
            | Self::MissingToken { .. }
            | Self::DataTokenMismatch { .. }
            | Self::UnknownContract { .. }
            | Self::SchemaViolation { .. }
            | Self::VendoredSchema { .. } => None,
        }
    }
}

impl Told for DocumentError {
    fn text(&self) -> Text {
        match self {
            Self::NonAsciiOrigin { origin } => text!("catalog-non-ascii-origin", origin),
            Self::EmptySnapshot => text!("catalog-empty-snapshot"),
            Self::MissingHash { field } => text!("catalog-missing-hash", field),
            Self::TokenReused { period } => text!("catalog-token-reused", period),
            Self::UnversionedPeriod { period } => text!("catalog-unversioned-period", period),
            Self::MissingToken { relation } => text!("catalog-missing-token", relation),
            Self::DataTokenMismatch { relation } => text!("catalog-data-token-mismatch", relation),
            Self::LiveMismatch { relation, live } => text!(
                "catalog-live-mismatch",
                relation,
                catalog_state = if *live {
                    "is live but listed in catalog_state"
                } else {
                    "is not live but missing from catalog_state"
                }
            ),
            Self::WithdrawnListed { relation } => text!("catalog-withdrawn-listed", relation),
            Self::UnknownRelation { relation } => text!("catalog-unknown-relation", relation),
            Self::UnknownContract { contract, version } => {
                text!("catalog-unknown-contract", contract, version)
            }
            Self::SchemaViolation {
                contract,
                pointer,
                message,
            } => text!("catalog-schema-violation", contract, pointer, message),
            Self::StateRule {
                relation,
                rule,
                reason,
            } => text!("catalog-state-rule", relation, rule, reason),
            Self::VendoredSchema { contract, reason } => {
                text!("catalog-vendored-schema", contract, reason)
            }
        }
    }
}

displayed!(DocumentError);
