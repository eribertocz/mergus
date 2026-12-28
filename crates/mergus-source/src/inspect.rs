//! Why a source could not be inspected: `mergus doctor --source` fails with
//! [`InspectError`] (MG-REQ-0431), and `mergus plan` warns with [`ImpactUnknown`] and shows
//! `unknown` (MG-REQ-0432.2).

use mergus_contracts::{Text, Told, displayed, text};

/// A source that `mergus doctor --source` could not reach or whose catalog it could not
/// read (MG-REQ-0008).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InspectError {
    /// The source could not be attached: no DuckDB is available, or the connection failed.
    Unreachable {
        /// The source name.
        source_name: String,
        /// Why.
        detail: Text,
    },
    /// The source was attached, but its catalog (`pg_index`) could not be read.
    Unreadable {
        /// The source name.
        source_name: String,
        /// Why.
        detail: Text,
    },
}

impl InspectError {
    /// The `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        "MG-0408"
    }
}

impl Told for InspectError {
    fn text(&self) -> Text {
        match self {
            Self::Unreachable {
                source_name,
                detail,
            } => text!("source-unreachable", source_name, detail),
            Self::Unreadable {
                source_name,
                detail,
            } => text!("source-unreadable", source_name, detail),
        }
    }
}

displayed!(InspectError);

/// A warning of `mergus plan`: what reading a source costs is unknown, because the source
/// could not be reached or read; `plan` still succeeds (MG-REQ-0432.2).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct ImpactUnknown {
    /// The source name.
    pub source_name: String,
    /// Why it could not be reached or read.
    pub reason: Text,
}

impl ImpactUnknown {
    /// The `MG-####` code of the warning (MG-REQ-0432.2).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        "MG-0409"
    }
}

impl Told for ImpactUnknown {
    fn text(&self) -> Text {
        text!(
            "source-impact-unknown",
            source_name = &self.source_name,
            reason = &self.reason
        )
    }
}

displayed!(ImpactUnknown);
