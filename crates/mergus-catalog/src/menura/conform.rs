//! The check of a catalog document against the JSON Schema of the pinned Menura release
//! (MG-REQ-0210.1), chosen by `contract` and `contract_version`, never by `$id`.

use mergus_contracts::Text;
use mergus_contracts::names::catalog::{CONTRACT, CONTRACT_VERSION};
use mergus_contracts::names::{
    MENURA_CATALOG_SCHEMA, MENURA_CATALOG_SCHEMA_VERSION, MENURA_CATALOG_STATE,
    MENURA_CATALOG_STATE_VERSION,
};
use serde_json::Value;

use super::error::DocumentError;

/// The vendored schema of `catalog_schema` of the pinned release (MG-REQ-0299.2).
const CATALOG_SCHEMA: &str =
    include_str!("../../../../vendor/menura/1.7.0/catalog-schema.schema.json");

/// The vendored schema of `catalog_state` of the pinned release (MG-REQ-0299.2).
const CATALOG_STATE: &str =
    include_str!("../../../../vendor/menura/1.7.0/catalog-state.schema.json");

/// The documents Mergus emits: their `contract`, `contract_version` and vendored schema.
const SCHEMAS: [(&str, &str, &str); 2] = [
    (
        MENURA_CATALOG_SCHEMA,
        MENURA_CATALOG_SCHEMA_VERSION,
        CATALOG_SCHEMA,
    ),
    (
        MENURA_CATALOG_STATE,
        MENURA_CATALOG_STATE_VERSION,
        CATALOG_STATE,
    ),
];

/// Checks the catalog document `document` against the vendored JSON Schema of the pinned
/// Menura release that its `contract` and `contract_version` select (MG-REQ-0210.1). Its
/// `$id`, if any, plays no part.
///
/// # Errors
///
/// Fails with [`DocumentError::UnknownContract`] when no vendored schema has its `contract`
/// and `contract_version`, with [`DocumentError::SchemaViolation`] at the first place where it
/// does not match the schema, and with [`DocumentError::VendoredSchema`] when the vendored
/// schema cannot be used.
pub fn check_document(document: &Value) -> Result<(), DocumentError> {
    let member = |name: &str| {
        document
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let (contract, version) = (member(CONTRACT), member(CONTRACT_VERSION));
    let Some((_, _, text)) = SCHEMAS
        .iter()
        .find(|(name, pinned, _)| *name == contract && *pinned == version)
    else {
        return Err(DocumentError::UnknownContract { contract, version });
    };
    let vendored = |reason: Text| DocumentError::VendoredSchema {
        contract: contract.clone(),
        reason,
    };
    let schema: Value =
        serde_json::from_str(text).map_err(|error| vendored(Text::verbatim(error.to_string())))?;
    let validator = jsonschema::draft202012::new(&schema)
        .map_err(|error| vendored(Text::verbatim(error.to_string())))?;
    match validator.iter_errors(document).next() {
        None => Ok(()),
        Some(error) => Err(DocumentError::SchemaViolation {
            contract: contract.clone(),
            pointer: error.instance_path().to_string(),
            message: Text::verbatim(error.to_string()),
        }),
    }
}
