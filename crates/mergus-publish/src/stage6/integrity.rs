//! The Menura of a publication: the checks it generates from the model and the schema of the
//! candidate (MG-REQ-0234), and what a project without a model has in their place.

use mergus_contracts::{Told, text};
use std::path::{Path, PathBuf};

use mergus_menura::{IntegrityChecks, IntegrityInputs, Menura};
use mergus_plan::StepFailure;
use serde_json::Value;

use super::checks::ProjectChecks;
use super::documents::Schema;
use crate::{Integrity, Summaries, Verified};

/// The file the `catalog_schema` of the committed version is written to for Menura, in the
/// scratch directory.
const SCHEMA_FILE: &str = "catalog_schema.json";

impl ProjectChecks<'_> {
    /// Writes `document` to the file `name` of the scratch directory and returns its path.
    pub(super) fn scratch_file(
        &self,
        name: &str,
        document: &Value,
    ) -> Result<PathBuf, StepFailure> {
        let path = self.ports.scratch.join(name);
        let bytes = mergus_contracts::canonical_json(document).into_bytes();
        self.ports
            .files
            .create_dir_all(self.ports.scratch)
            .and_then(|()| self.ports.files.write(&path, &bytes))
            .map_err(|error| {
                let operation = text!("publish-to-write-scratch", path = path.display());
                self.storage(name, operation, error.text())
            })?;
        Ok(path)
    }

    /// The Menura of this publication.
    pub(super) fn menura(&self) -> Menura<'_> {
        let ports = self.ports;
        Menura::at(ports.process, ports.environment_variables, self.menura)
    }

    /// Runs `menura integrity-checks` on `model` and `schema`.
    pub(super) fn generate(
        &self,
        model: &Path,
        schema: &Schema,
    ) -> Result<IntegrityChecks, StepFailure> {
        let path = self.scratch_file(SCHEMA_FILE, &schema.document)?;
        let schema_id = format!("{}@{}", schema.id.origin, schema.id.snapshot);
        let inputs = IntegrityInputs {
            model,
            catalog_schema: &path,
            model_hash: "",
            schema_document_id: &schema_id,
        };
        self.menura()
            .integrity_checks(None, &inputs)
            .map_err(|error| StepFailure {
                rule: None,
                name: "integrity_checks".to_owned(),
                code: Some(error.code()),
                message: error.text(),
            })
    }
}

/// What step 3 gives for a project without metrics, whose `catalog_schema` is `schema`: nothing
/// was checked (MG-REQ-0751.1).
pub(super) fn unverified(schema: Schema) -> Verified {
    Verified {
        integrity: Integrity::default(),
        schema_document_id: schema.id,
        schema: schema.bytes,
        model_hash: None,
        summary_checks: Vec::new(),
        summaries: Summaries::default(),
    }
}
