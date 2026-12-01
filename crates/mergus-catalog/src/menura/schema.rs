//! The `catalog_schema` document (MG-REQ-0211, MG-REQ-0215, MG-REQ-0216) and the hashes
//! copied from Menura (MG-REQ-0214).

use std::collections::BTreeSet;

use mergus_contracts::names::catalog::{
    COLUMNS, CONTRACT, CONTRACT_VERSION, DOCUMENT_ID, ENGINE, LOGICAL_TYPE, NAME, NULLABLE, ORIGIN,
    PHYSICAL_TYPE, RELATIONS, SNAPSHOT, SOURCE, VERSION,
};
use mergus_contracts::names::{MENURA_CATALOG_CONTRACT_VERSION, MENURA_CATALOG_SCHEMA};
use serde_json::{Value, json};

use super::error::DocumentError;
use super::types::{LogicalType, logical_type};
use crate::layout::DocumentId;

/// Returns the `document_id` of a catalog document (MG-REQ-0211): `origin` is
/// `<engine>:<environment>`, the engine of the environment's gold and the environment name,
/// such as `ducklake:prod` (MG-REQ-0211.1); `snapshot` is the storage version where the data
/// was last written.
///
/// # Errors
///
/// Fails with [`DocumentError::NonAsciiOrigin`] when the origin is not ASCII, and with
/// [`DocumentError::EmptySnapshot`] when `snapshot` is empty.
pub fn document_id(
    engine: &str,
    environment: &str,
    snapshot: &str,
) -> Result<DocumentId, DocumentError> {
    let origin = format!("{engine}:{environment}");
    if !origin.is_ascii() {
        return Err(DocumentError::NonAsciiOrigin { origin });
    }
    if snapshot.is_empty() {
        return Err(DocumentError::EmptySnapshot);
    }
    Ok(DocumentId {
        origin,
        snapshot: snapshot.to_owned(),
    })
}

/// Returns a `document_id` or a version token as the catalog documents write it.
pub(crate) fn token(origin: &str, snapshot: &str) -> Value {
    json!({ORIGIN: origin, SNAPSHOT: snapshot})
}

/// The engine that stores the relations of a `catalog_schema`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineVersion {
    /// Its name, such as `duckdb`.
    pub name: String,
    /// Its version.
    pub version: String,
}

/// One column of a relation, with its type as the storage names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaColumn {
    /// The column name.
    pub name: String,
    /// The storage type, such as `DECIMAL(18,2)`; it is the column's `physical_type`.
    pub storage_type: String,
}

/// One relation of a `catalog_schema`: a gold model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaRelation {
    /// The relation's `source`.
    pub source: String,
    /// Its columns, in order.
    pub columns: Vec<SchemaColumn>,
    /// The columns that a blocking `not_null` test of the model names, directly or by
    /// pattern (MG-REQ-0216.1), resolved by the caller.
    pub not_null: BTreeSet<String>,
}

/// A column whose storage type maps to `unsupported` (MG-REQ-0215).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsupportedType {
    /// The relation.
    pub relation: String,
    /// The column.
    pub column: String,
    /// Its storage type.
    pub storage_type: String,
}

/// A `catalog_schema` document and the warnings it raised.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogSchema {
    /// The document.
    pub document: Value,
    /// One warning per column of an unsupported type, in document order.
    pub warnings: Vec<UnsupportedType>,
}

/// Builds the `catalog_schema` document `id` of `relations`, stored by `engine`. Each column
/// has the logical type of its storage type (MG-REQ-0215) and is `nullable` unless the
/// relation's `not_null` names it (MG-REQ-0216).
#[must_use]
pub fn catalog_schema(
    id: &DocumentId,
    engine: &EngineVersion,
    relations: &[SchemaRelation],
) -> CatalogSchema {
    let mut warnings = Vec::new();
    let relations: Vec<Value> = relations
        .iter()
        .map(|relation| schema_relation(relation, &mut warnings))
        .collect();
    let document = json!({
        CONTRACT: MENURA_CATALOG_SCHEMA,
        CONTRACT_VERSION: MENURA_CATALOG_CONTRACT_VERSION,
        DOCUMENT_ID: token(&id.origin, &id.snapshot),
        ENGINE: {NAME: engine.name, VERSION: engine.version},
        RELATIONS: relations,
    });
    CatalogSchema { document, warnings }
}

fn schema_relation(relation: &SchemaRelation, warnings: &mut Vec<UnsupportedType>) -> Value {
    let columns: Vec<Value> = relation
        .columns
        .iter()
        .map(|column| {
            let logical = logical_type(&column.storage_type);
            if logical == LogicalType::Unsupported {
                warnings.push(UnsupportedType {
                    relation: relation.source.clone(),
                    column: column.name.clone(),
                    storage_type: column.storage_type.clone(),
                });
            }
            json!({
                NAME: column.name,
                LOGICAL_TYPE: logical.to_json(),
                PHYSICAL_TYPE: column.storage_type,
                NULLABLE: !relation.not_null.contains(&column.name),
            })
        })
        .collect();
    json!({SOURCE: relation.source, COLUMNS: columns})
}

/// Returns the hash `field` of the Menura document `document`, such as the `model_hash` of
/// `integrity_checks`, copied verbatim: Mergus never computes or normalizes it (MG-REQ-0214).
///
/// # Errors
///
/// Fails with [`DocumentError::MissingHash`] when `document` has no string member `field`.
pub fn copy_hash(document: &Value, field: &str) -> Result<String, DocumentError> {
    document
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| DocumentError::MissingHash {
            field: field.to_owned(),
        })
}
