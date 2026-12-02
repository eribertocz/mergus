//! Why a catalog document cannot be built or published.

/// The code of a state whose relations do not match the live tables of the manifest
/// (MG-REQ-0219).
const LIVE_MISMATCH: &str = "MG-0208";

/// Why a `catalog_schema` or `catalog_state` cannot be built, or fails its check before
/// publication. [`DocumentError::code`] gives the code of the check of MG-REQ-0219; the
/// others are errors of the caller, which reports them with its own code.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    /// The `origin` of a document is not ASCII (MG-REQ-0211).
    #[error("the catalog origin `{origin}` is not ASCII")]
    NonAsciiOrigin {
        /// The origin.
        origin: String,
    },
    /// The `snapshot` of a document is empty (MG-REQ-0211).
    #[error("the storage snapshot of a catalog document is empty")]
    EmptySnapshot,
    /// A Menura document has no string member that holds the hash to copy (MG-REQ-0214).
    #[error("the Menura document has no hash `{field}` to copy")]
    MissingHash {
        /// The member.
        field: String,
    },
    /// A changed period would keep its token (MG-REQ-0213).
    #[error("the period `{period}` changed but would keep its token")]
    TokenReused {
        /// The period.
        period: String,
    },
    /// A period with rows has no token and is not marked as changed (MG-REQ-0213).
    #[error("the period `{period}` has rows but no token")]
    UnversionedPeriod {
        /// The period.
        period: String,
    },
    /// A table that is not live has no `row_count`, or, unpartitioned, no `data_token`
    /// (MG-REQ-0218.1).
    #[error("the relation `{relation}` is not live but has no data token or row count")]
    MissingToken {
        /// The relation.
        relation: String,
    },
    /// The `data_token` of a partitioned table changed without a period token changing, or
    /// the other way round (MG-REQ-0218.2).
    #[error(
        "the data token of the relation `{relation}` does not change exactly when one of its \
         period tokens changes"
    )]
    DataTokenMismatch {
        /// The relation.
        relation: String,
    },
    /// A relation of the schema is listed in the state although its table is `live`, or is
    /// missing from the state although its table is not (MG-REQ-0219).
    #[error(
        "the relation `{relation}` {}",
        if *live {
            "is live but listed in catalog_state"
        } else {
            "is not live but missing from catalog_state"
        }
    )]
    LiveMismatch {
        /// The relation.
        relation: String,
        /// Whether its table is `live` in the manifest.
        live: bool,
    },
    /// A relation of the schema has no manifest table whose `name` is its `source`
    /// (MG-REQ-0219.1).
    #[error("the relation `{relation}` has no table in the manifest")]
    UnknownRelation {
        /// The relation.
        relation: String,
    },
}

impl DocumentError {
    /// Returns the `MG-####` code of the error: `MG-0208` for the check of MG-REQ-0219, `None`
    /// for the others.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::LiveMismatch { .. } | Self::UnknownRelation { .. } => Some(LIVE_MISMATCH),
            Self::NonAsciiOrigin { .. }
            | Self::EmptySnapshot
            | Self::MissingHash { .. }
            | Self::TokenReused { .. }
            | Self::UnversionedPeriod { .. }
            | Self::MissingToken { .. }
            | Self::DataTokenMismatch { .. } => None,
        }
    }
}
