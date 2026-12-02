//! The `integrity_checks` of a model and a schema, regenerated when either changes
//! (MG-REQ-0236).

use std::path::Path;

use serde_json::Value;

/// The `menura.integrity_checks` document, and the model and schema it was generated for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrityChecks {
    /// The `model_hash` of the model it was generated for.
    pub model_hash: String,
    /// The `schema_document_id` of the `catalog_schema` it was generated for.
    pub schema_document_id: String,
    /// The document, checked against the vendored schema.
    pub document: Value,
}

impl IntegrityChecks {
    /// Whether it was generated for the model and the schema of `inputs` (MG-REQ-0236).
    #[must_use]
    pub fn is_current(&self, inputs: &IntegrityInputs<'_>) -> bool {
        self.model_hash == inputs.model_hash && self.schema_document_id == inputs.schema_document_id
    }
}

/// The model and the schema `integrity_checks` are generated for.
#[derive(Clone, Copy, Debug)]
pub struct IntegrityInputs<'a> {
    /// The Ossie model file (MG-REQ-0231).
    pub model: &'a Path,
    /// The `catalog_schema` file.
    pub catalog_schema: &'a Path,
    /// The `model_hash` of the model.
    pub model_hash: &'a str,
    /// The `schema_document_id` of the `catalog_schema`.
    pub schema_document_id: &'a str,
}
