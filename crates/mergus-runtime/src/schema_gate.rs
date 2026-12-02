//! The schema gate of stage 4 (MG-REQ-0232): Menura `validate` on the candidate
//! `catalog_schema`, compared with the report of the published one.

use std::path::Path;

use mergus_menura::{Finding, Menura, MenuraError};
use mergus_plan::{Gate, GateCheck, GateError};

/// The code of an error or a new warning that blocks a publication (MG-REQ-0232).
pub const SCHEMA_GATE_BLOCKED: &str = "MG-0209";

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
    /// The published schema.
    pub published: PublishedSchema<'a>,
}

/// Checks the schema gate (MG-REQ-0232). A candidate equal to the published schema passes
/// without running Menura. Otherwise Menura `validate` runs with the current model and the
/// candidate, then, when a schema is published, with the published one; every error of the
/// candidate's report, and every `W0*` warning the published report lacks with the same code
/// and location (all of them when nothing is published), is one `MG-0209` error of
/// [`Gate::SchemaGate`].
///
/// # Errors
///
/// Fails with the [`MenuraError`] of a program that is missing or prints no valid validation
/// report.
pub fn schema_gate(
    menura: &Menura<'_>,
    change: &SchemaChange<'_>,
) -> Result<GateCheck, MenuraError> {
    let published = match change.published {
        PublishedSchema::Same => return Ok(GateCheck::Checked(Vec::new())),
        PublishedSchema::None => None,
        PublishedSchema::Different(path) => Some(path),
    };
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
        message: format!(
            "Menura `validate` reports `{}` at `{}`: {}",
            finding.code,
            finding.place(),
            finding.message
        ),
        fix: "change the model or the tables so that Menura accepts the new schema".to_owned(),
    }
}
