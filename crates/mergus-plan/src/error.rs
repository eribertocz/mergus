//! Why a plan cannot be made.

use mergus_contracts::{EmitError, Text, Told, displayed, text};
use thiserror::Error;

use crate::Gate;

/// Why a plan cannot be made. Every variant but [`PlanError::Refresh`] is an internal error:
/// the caller passed models or a request that the read project and the CLI never produce.
#[derive(Debug, Error)]
pub enum PlanError {
    /// A selected name is not a model of the project.
    UnknownSelected(String),
    /// The models read one another in a cycle, so no order exists.
    Cycle(Vec<String>),
    /// Stage 4 was given no result for a gate other than credentials.
    GateNotGiven(Gate),
    /// Stage 4 was not told whether a required secret reference resolves.
    ExistenceNotGiven(String),
    /// Errors given under one gate name another gate.
    GateMismatch {
        /// The gate the errors were given under.
        filed: Gate,
        /// The gate the error names.
        found: Gate,
    },
    /// A gate is said to wait for a phase that is empty, not a version, or not after the
    /// current one.
    PhaseNotLater {
        /// The gate.
        gate: Gate,
        /// The phase given.
        phase: String,
    },
    /// A gate other than the schema gate is said to be checked in stage 6 (MG-REQ-0720.2).
    NotInStage6(Gate),
    /// A model reads a table that is not a model and has no version in the request
    /// (MG-REQ-0711.3).
    NoToken {
        /// The model.
        model: String,
        /// The input.
        input: String,
    },
    /// The execution fields of a step break a condition of MG-REQ-0747.4 that the schema
    /// cannot express.
    ExecutionFields {
        /// The model of the step.
        model: String,
        /// The condition broken.
        broken: Text,
    },
    /// Models whose refresh options are invalid (MG-REQ-0654, MG-REQ-0657.2, MG-REQ-0661),
    /// in model name order; each error carries its code.
    Refresh(Vec<RefreshError>),
    /// An option holds a value the read project never gives.
    BadOption {
        /// The model.
        model: String,
        /// The option.
        option: String,
    },
    /// A backfill names a model that is not selected.
    UnknownBackfill(String),
    /// A backfill ends before it starts.
    InvertedBackfill(String),
    /// The plan does not match the `mergus_plan` contract.
    Emit(#[from] EmitError),
}

impl Told for PlanError {
    fn text(&self) -> Text {
        match self {
            Self::UnknownSelected(detail) => text!("plan-unknown-selected", detail),
            Self::Cycle(detail) => text!("plan-cycle", models = detail.join(", ")),
            Self::GateNotGiven(detail) => text!("plan-gate-not-given", detail = detail.to_string()),
            Self::ExistenceNotGiven(detail) => text!("plan-existence-not-given", detail),
            Self::GateMismatch { filed, found } => text!(
                "plan-gate-mismatch",
                found = found.to_string(),
                filed = filed.to_string()
            ),
            Self::PhaseNotLater { gate, phase } => text!(
                "plan-phase-not-later",
                gate = gate.to_string(),
                phase,
                current = crate::gate::CURRENT_PHASE
            ),
            Self::NotInStage6(detail) => text!("plan-not-in-stage6", detail = detail.to_string()),
            Self::NoToken { model, input } => text!("plan-no-token", model, input),
            Self::ExecutionFields { model, broken } => {
                text!("plan-execution-fields", model, broken)
            }
            Self::Refresh(error) => text!(
                "plan-refresh",
                errors = error.iter().map(Told::text).collect::<Vec<_>>()
            ),
            Self::BadOption { model, option } => text!("plan-bad-option", option, model),
            Self::UnknownBackfill(detail) => text!("plan-unknown-backfill", detail),
            Self::InvertedBackfill(detail) => text!("plan-inverted-backfill", detail),
            Self::Emit(error) => error.text(),
        }
    }
}

displayed!(PlanError);

/// Why the refresh of a model cannot be planned. Each error has its `MG-06xx` code
/// (MG-REQ-0008) and exit code 1 (MG-REQ-0654.1).
#[derive(Clone, Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefreshError {
    /// An `incremental` model has neither `partition_by` nor `key` (MG-REQ-0654).
    IncrementalWithoutPeriodOrKey {
        /// The model.
        model: String,
    },
    /// A `history` model lacks `key`, `by` or both (MG-REQ-0661).
    HistoryWithout {
        /// The model.
        model: String,
        /// The options it lacks, `key` before `by`.
        missing: Vec<&'static str>,
    },
    /// A backfilled model has no `partition_by` (MG-REQ-0657.2).
    BackfillWithoutPartition {
        /// The model.
        model: String,
    },
    /// A backfilled `history` model's rebuild is not confirmed (MG-REQ-0657.4).
    BackfillWithoutRebuild {
        /// The model.
        model: String,
    },
}

impl RefreshError {
    /// The model the error is about.
    #[must_use]
    pub fn model(&self) -> &str {
        match self {
            Self::IncrementalWithoutPeriodOrKey { model }
            | Self::HistoryWithout { model, .. }
            | Self::BackfillWithoutPartition { model }
            | Self::BackfillWithoutRebuild { model } => model,
        }
    }

    /// The `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::IncrementalWithoutPeriodOrKey { .. } => "MG-0604",
            Self::HistoryWithout { .. } => "MG-0605",
            Self::BackfillWithoutPartition { .. } | Self::BackfillWithoutRebuild { .. } => {
                "MG-0606"
            }
        }
    }
}

impl Told for RefreshError {
    fn text(&self) -> Text {
        match self {
            Self::IncrementalWithoutPeriodOrKey { model } => {
                text!("plan-incremental-without-period-or-key", model)
            }
            Self::HistoryWithout { model, missing } => text!(
                "plan-history-without",
                model,
                missing = match missing.as_slice() {
                    [only] => only,
                    _ => "both",
                }
            ),
            Self::BackfillWithoutPartition { model } => {
                text!("plan-backfill-without-partition", model)
            }
            Self::BackfillWithoutRebuild { model } => text!("plan-backfill-without-rebuild", model),
        }
    }
}

displayed!(RefreshError);
