//! Why a check of Menura cannot run.

use mergus_contracts::{Text, Told, displayed, text};

/// A check of kind `summary` that lacks a member Mergus needs and never infers
/// (MG-REQ-0237.2), as a contract version before 1.5.0 allows.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct MissingMember {
    /// The check.
    pub check_id: String,
    /// The summary it verifies.
    pub target: String,
    /// The member it lacks.
    pub member: &'static str,
}

impl Told for MissingMember {
    fn text(&self) -> Text {
        text!(
            "menura-missing-member",
            check_id = &self.check_id,
            target = &self.target,
            member = &self.member
        )
    }
}

displayed!(MissingMember);

/// Why the parameters of a query cannot be bound.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BindError {
    /// The positions are not 1 to the number of parameters, each once.
    Positions {
        /// The number of parameters.
        count: usize,
    },
    /// A parameter is bound to `period_from` or `period_to`, which only the queries of a
    /// summary have (MG-REQ-0237.2).
    Period {
        /// Its position.
        position: u32,
    },
    /// A fixed value is a JSON array or object.
    NotScalar {
        /// Its position.
        position: u32,
    },
}

impl Told for BindError {
    fn text(&self) -> Text {
        match self {
            Self::Positions { count } => text!("menura-positions", count),
            Self::Period { position } => text!("menura-period", position),
            Self::NotScalar { position } => text!("menura-not-scalar", position),
        }
    }
}

displayed!(BindError);
