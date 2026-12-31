//! The checks of a publication of a world.

use super::*;

/// The steps of stage 6 the caller gives; the step `fail` fails.
#[derive(Debug, Default)]
pub struct Checks {
    pub fail: Option<PublicationStep>,
}

impl Checks {
    pub(super) fn step(&self, step: PublicationStep) -> Result<(), StepFailure> {
        if self.fail == Some(step) {
            return Err(StepFailure {
                rule: None,
                name: step.to_string(),
                code: None,
                message: Text::verbatim(format!("the {step} failed")),
            });
        }
        Ok(())
    }
}

impl PublicationChecks for Checks {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        self.step(PublicationStep::Tests)?;
        Ok(Gate::default())
    }

    fn check_schema(&mut self) -> Result<Vec<mergus_plan::GateError>, StepFailure> {
        Ok(Vec::new())
    }

    fn describe(&mut self, version: &VersionRef) -> Result<Verified, StepFailure> {
        Ok(verified(version))
    }

    fn check_integrity(
        &mut self,
        _version: &VersionRef,
        _verified: &Verified,
    ) -> Result<Integrity, StepFailure> {
        self.step(PublicationStep::Integrity)?;
        Ok(Integrity::default())
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        _tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        self.step(PublicationStep::Documents)?;
        let id = DocumentId {
            origin: "ducklake:prod".to_owned(),
            snapshot: version.as_str().to_owned(),
        };
        let (schema, state) = empty_documents(&id);
        Ok(Documents {
            schema_document_id: id.clone(),
            schema: Some(schema),
            state_document_id: id,
            state,
            model_hash: Some("sha256:00".to_owned()),
        })
    }
}

/// What step 3 gives at `version`: no check, and the schema the documents name.
fn verified(version: &VersionRef) -> Verified {
    Verified {
        integrity: Integrity::default(),
        schema_document_id: DocumentId {
            origin: "ducklake:prod".to_owned(),
            snapshot: version.as_str().to_owned(),
        },
        schema: None,
        model_hash: Some("sha256:00".to_owned()),
        checks: Vec::new(),
        summaries: mergus_publish::Summaries::default(),
    }
}

/// A `catalog_schema` and a `catalog_state` of no relation, valid against Menura's schemas
/// (MG-REQ-0210.1), whose identifiers are `id`.
fn empty_documents(id: &DocumentId) -> (Vec<u8>, Vec<u8>) {
    let engine = mergus_catalog::EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let schema = mergus_catalog::catalog_schema(id, &engine, &[]).document;
    let state = mergus_catalog::catalog_state(id, id, &[], &BTreeMap::new()).unwrap();
    (
        schema.to_string().into_bytes(),
        state.to_string().into_bytes(),
    )
}
