//! Step 1 of stage 6, after the tests: the schema gate on the `catalog_schema` the candidates
//! would produce, before anything is committed (MG-REQ-0720.2).

use mergus_catalog::SchemaRelation;
use mergus_contracts::{Text, Told, text};
use mergus_plan::{GateCheck, GateError, StepFailure};
use mergus_ports::DatabaseLocation;

use super::checks::{ProjectChecks, Relation};
use super::documents::{self, Schema};
use super::{INTERNAL, candidate, failure};
use crate::{GOLD_STORAGE, PublishedSchema, SchemaChange, schema_gate};

/// The file the candidate `catalog_schema` is written to for the schema gate, in the scratch
/// directory.
const CANDIDATE_FILE: &str = "candidate_catalog_schema.json";

/// The file the published `catalog_schema` is written to for the schema gate, in the scratch
/// directory.
const PUBLISHED_FILE: &str = "published_catalog_schema.json";

impl ProjectChecks<'_> {
    /// The `catalog_schema` the candidates would produce: each written table described from
    /// its candidate, on a session the run's token interrupts, each other table from the
    /// latest version of gold, except the summaries, which the schema gate does not see
    /// (MG-REQ-0237.7). Its snapshot is the run, as no version exists yet.
    fn candidate_schema(&self) -> Result<Schema, StepFailure> {
        let storage = |name: &str, message: Text| {
            failure(
                name,
                GOLD_STORAGE,
                text!("publish-candidates-not-described", message),
            )
        };
        let mut candidates = self
            .ports
            .database
            .connect(&DatabaseLocation::InMemory)
            .map_err(|error| storage("catalog_schema", error.text()))?;
        candidates.interrupt_on(self.ports.cancel);
        let summaries = self.previous_state().builds;
        let mut described = Vec::new();
        for relation in self.relations()? {
            if summaries.contains_key(relation.name) {
                continue;
            }
            let Relation {
                name,
                place,
                not_null,
                rows,
            } = relation;
            let columns = if let Some(rows) = rows {
                candidate::load(candidates.as_mut(), name, (self.ports.files, rows))
                    .map_err(|error| storage(name, error.text()))?;
                documents::local_columns(candidates.as_mut(), name)
                    .map_err(|message| storage(name, message))?
            } else {
                let mut gold = self.gold.session.connection();
                documents::gold_columns(gold.as_mut(), place, None, &|_| None).map_err(
                    |message| self.storage(name, text!("publish-to-be-described"), message),
                )?
            };
            described.push(SchemaRelation {
                source: name.to_owned(),
                columns,
                not_null,
            });
        }
        self.assemble(candidates.as_mut(), self.ports.run_id, &described)
    }

    /// Every error of the schema gate on the candidates that blocks: none when the run
    /// forces the gate, which reports them instead (MG-REQ-0233.2). A gate that cannot decide
    /// still fails (MG-REQ-0233.3).
    pub(super) fn blocking_schema_errors(&self) -> Result<Vec<GateError>, StepFailure> {
        let errors = self.schema_errors()?;
        match self.ports.force_schema {
            Some(force) if !errors.is_empty() => {
                force.forced(&errors).map_err(|message| {
                    failure(
                        "schema_gate",
                        INTERNAL,
                        text!("publish-forced-not-recorded", message),
                    )
                })?;
                Ok(Vec::new())
            }
            _ => Ok(errors),
        }
    }

    /// Every error of the schema gate on the candidates; none for a project without metrics, whose
    /// gate has nothing to check (MG-REQ-0751.1).
    fn schema_errors(&self) -> Result<Vec<GateError>, StepFailure> {
        let Some(model) = self.model else {
            return Ok(Vec::new());
        };
        let candidate = self.candidate_schema()?;
        let candidate_path = self.scratch_file(CANDIDATE_FILE, &candidate.document)?;
        let previous = documents::previous_schema(self.catalog, self.previous);
        let published_path = match (&candidate.bytes, previous) {
            (Some(_), Some((_, document))) => Some(self.scratch_file(PUBLISHED_FILE, &document)?),
            _ => None,
        };
        let published = match (&candidate.bytes, &published_path) {
            (None, _) => PublishedSchema::Same,
            (Some(_), None) => PublishedSchema::None,
            (Some(_), Some(path)) => PublishedSchema::Different(path),
        };
        let change = SchemaChange {
            model,
            candidate: &candidate_path,
            candidate_document: &candidate.document,
            published,
        };
        let menura = self.menura();
        match schema_gate(&menura, &change) {
            Ok(GateCheck::Checked(errors)) => Ok(errors),
            Ok(GateCheck::NotApplicable { .. } | GateCheck::InStage6) => Err(failure(
                "schema_gate",
                INTERNAL,
                text!("publish-gate-not-checked"),
            )),
            Err(error) => Err(failure("schema_gate", error.code(), error.text())),
        }
    }
}
