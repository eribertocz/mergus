//! Step 6, first: the catalog documents of a publication are checked before either is
//! written (MG-REQ-0210.1, MG-REQ-0210.3).

use mergus_catalog::{CatalogStore, DocumentKind, check_document, check_state_rules};
use mergus_contracts::{Told, text};
use serde_json::Value;

use super::error::{PublicationStep, PublishError};
use super::stage::Documents;

/// Checks the new `catalog_schema` and the `catalog_state` against the vendored JSON Schemas
/// of the pinned Menura release (MG-REQ-0210.1); a schema already stored is not checked again.
/// Then the CAT-8 rules of the state against
/// the schema it names: the new one, or the stored one when the structure did not change
/// (MG-REQ-0210.3). A document that fails is never written.
pub(super) fn conform(
    catalog: &CatalogStore<'_>,
    documents: &Documents,
) -> Result<(), PublishError> {
    let schema = match &documents.schema {
        Some(bytes) => parse(bytes)?,
        None => {
            let bytes = catalog
                .read_document(DocumentKind::Schema, &documents.schema_document_id)
                .map_err(|source| PublishError::Catalog {
                    step: PublicationStep::Documents,
                    source,
                })?;
            parse(&bytes)?
        }
    };
    let state = parse(&documents.state)?;
    let new_schema = documents.schema.is_some().then_some(&schema);
    for document in new_schema.into_iter().chain([&state]) {
        check_document(document).map_err(|error| PublishError::InvalidDocument {
            reason: error.text(),
        })?;
    }
    check_state_rules(&state, &schema).map_err(PublishError::StateRule)
}

fn parse(bytes: &[u8]) -> Result<Value, PublishError> {
    serde_json::from_slice(bytes).map_err(|error| PublishError::InvalidDocument {
        reason: text!("publish-document-not-json", error),
    })
}
