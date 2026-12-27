//! The schema gate, run in stage 6, step 1 (MG-REQ-0232, MG-REQ-0720.2): the candidate
//! `catalog_schema` checked against Menura's vendored schema (MG-REQ-0210.1), then Menura
//! `validate` on it, compared with the report of the published one (MG-REQ-0210.2).

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use mergus_catalog::check_document;
use mergus_menura::{Finding, Menura, MenuraError};
use mergus_plan::{Gate, GateCheck, GateError};
use serde_json::Value;

/// The code of an error or a new warning that blocks a publication (MG-REQ-0232).
pub const SCHEMA_GATE_BLOCKED: &str = "MG-0209";

/// The code of the warning that holds the reason a run forces the schema gate
/// (MG-REQ-0233.2).
pub const SCHEMA_GATE_FORCED: &str = "MG-0214";

/// Where a run given `--force-schema` and `--reason` reports the findings of the schema gate
/// it publishes despite (MG-REQ-0233).
pub trait SchemaForce {
    /// Emits and journals `findings`, each an `MG-0209` error the schema gate would block
    /// with, as warnings followed by the reason, before stage 6 goes on (MG-REQ-0233.2).
    ///
    /// # Errors
    ///
    /// Fails, with the reason, when they cannot be recorded; stage 6 then fails.
    fn forced(&self, findings: &[GateError]) -> Result<(), Text>;
}

/// The code of an internal error: a candidate Mergus built that does not match Menura's
/// schema (MG-1304).
const INTERNAL: &str = "MG-1304";

/// Why the schema gate could not decide.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SchemaGateError {
    /// Menura is missing or printed no valid validation report.
    Menura(#[from] MenuraError),
    /// The candidate does not match the vendored JSON Schema of the pinned Menura release
    /// (MG-REQ-0210.1), so Menura was not run and nothing is published.
    InvalidCandidate {
        /// Why the candidate does not match.
        reason: String,
    },
}

impl SchemaGateError {
    /// Returns the `MG-####` code of the error: Menura's, or `MG-1304` for a candidate that
    /// does not match the schema.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Menura(error) => error.code(),
            Self::InvalidCandidate { .. } => INTERNAL,
        }
    }
}

impl Told for SchemaGateError {
    fn text(&self) -> Text {
        match self {
            Self::Menura(error) => error.text(),
            Self::InvalidCandidate { reason } => text!("publish-invalid-candidate", reason),
        }
    }
}

displayed!(SchemaGateError);

/// The published `catalog_schema`, as the candidate compares with it.
#[derive(Clone, Copy, Debug)]
pub enum PublishedSchema<'a> {
    /// Nothing is published yet.
    None,
    /// The candidate is the published schema: nothing changes.
    Same,
    /// The file of the published schema, which the candidate differs from.
    Different(&'a Path),
}

/// The change of `catalog_schema` a publication would make.
#[derive(Clone, Copy, Debug)]
pub struct SchemaChange<'a> {
    /// The current Ossie model file (MG-REQ-0231).
    pub model: &'a Path,
    /// The file of the candidate `catalog_schema`.
    pub candidate: &'a Path,
    /// The candidate `catalog_schema`, as that file holds it.
    pub candidate_document: &'a Value,
    /// The published schema.
    pub published: PublishedSchema<'a>,
}

/// Checks the schema gate (MG-REQ-0232). A candidate equal to the published schema passes
/// without running Menura. Otherwise the candidate is checked against the vendored JSON Schema
/// of the pinned Menura release (MG-REQ-0210.1), then Menura `validate` runs with the current
/// model and the
/// candidate, then, when a schema is published, with the published one; every error of the
/// candidate's report, and every `W0*` warning the published report lacks with the same code
/// and location (all of them when nothing is published), is one `MG-0209` error of
/// [`Gate::SchemaGate`].
///
/// # Errors
///
/// Fails with [`SchemaGateError::InvalidCandidate`] when the candidate does not match the
/// vendored schema, and with the [`MenuraError`] of a program that is missing or prints no
/// valid validation report.
pub fn schema_gate(
    menura: &Menura<'_>,
    change: &SchemaChange<'_>,
) -> Result<GateCheck, SchemaGateError> {
    let published = match change.published {
        PublishedSchema::Same => return Ok(GateCheck::Checked(Vec::new())),
        PublishedSchema::None => None,
        PublishedSchema::Different(path) => Some(path),
    };
    check_document(change.candidate_document).map_err(|error| {
        SchemaGateError::InvalidCandidate {
            reason: error.to_string(),
        }
    })?;
    let candidate = menura.validate(change.model, change.candidate)?;
    let published = published
        .map(|path| menura.validate(change.model, path))
        .transpose()?;
    Ok(GateCheck::Checked(
        candidate
            .blocking(published.as_ref())
            .iter()
            .map(blocked)
            .collect(),
    ))
}

/// The gate error of one finding that blocks.
fn blocked(finding: &Finding) -> GateError {
    GateError {
        gate: Gate::SchemaGate,
        code: SCHEMA_GATE_BLOCKED,
        model: None,
        step: None,
        message: text!(
            "publish-menura-reports",
            code = &finding.code,
            place = finding.place(),
            message = &finding.message
        ),
        fix: text!("publish-fix-schema"),
    }
}
