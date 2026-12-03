//! Steps 6 to 8 of stage 6: the catalog documents are stored, then the manifest is checked,
//! sealed and written, and the pointer moves (MG-REQ-0901).

use mergus_adapter::VersionRef;
use mergus_catalog::{
    CatalogError, CatalogStore, DocumentId, DocumentKind, ManifestId, Publication,
};
use mergus_contracts::generated::mergus_manifest_v1::Table;

use super::error::{PublicationStep, PublishError};
use super::invariant::check_complete;
use super::manifest::{Previous, manifest};
use super::stage::{Documents, Stage6};

/// What the manifest of a publication is built from.
pub(super) struct Body<'b> {
    pub(super) manifest_id: &'b ManifestId,
    pub(super) previous: Option<&'b Previous>,
    pub(super) documents: &'b Documents,
    pub(super) tables: Vec<Table>,
    /// The logical names of the tables of the plan, in order.
    pub(super) expected: &'b [String],
    /// The version committed in step 2.
    pub(super) version: &'b VersionRef,
}

/// Steps 7 and 8: checks that the manifest is complete (INV-01), seals it, writes it and
/// moves the pointer through the writer of `mergus-catalog`.
pub(super) fn write_manifest(stage: &Stage6<'_>, body: Body<'_>) -> Result<(), PublishError> {
    let now = stage.clock.now();
    let Body {
        manifest_id,
        previous,
        documents,
        tables,
        expected,
        version,
    } = body;
    let manifest = manifest(stage, manifest_id, previous, documents, tables, now)?;
    check_complete(&manifest, expected, version)?;
    let sealed =
        mergus_catalog::seal(manifest, previous.map(Previous::hash)).map_err(|source| {
            PublishError::Chain {
                step: PublicationStep::Manifest,
                source,
            }
        })?;
    let publication = Publication {
        schema: documents.schema.as_deref(),
        state: &documents.state,
        manifest: &sealed,
        moved_at: now,
        clock: stage.clock,
    };
    stage
        .catalog
        .publish(&publication)
        .map_err(|source| PublishError::Catalog {
            step: written_at(&source),
            source,
        })
}

/// Step 6: stores the new `catalog_schema`, then the `catalog_state`. A document already
/// stored with the same bytes is kept: a publication that wrote no table keeps the previous
/// snapshot.
pub(super) fn write_documents(
    catalog: &CatalogStore<'_>,
    documents: &Documents,
) -> Result<(), PublishError> {
    let failed = |source| PublishError::Catalog {
        step: PublicationStep::Documents,
        source,
    };
    if let Some(schema) = &documents.schema {
        keep(
            catalog,
            DocumentKind::Schema,
            &documents.schema_document_id,
            schema,
        )
        .map_err(failed)?;
    }
    keep(
        catalog,
        DocumentKind::State,
        &documents.state_document_id,
        &documents.state,
    )
    .map_err(failed)
}

fn keep(
    catalog: &CatalogStore<'_>,
    kind: DocumentKind,
    id: &DocumentId,
    bytes: &[u8],
) -> Result<(), CatalogError> {
    match catalog.write_document(kind, id, bytes) {
        Err(error @ CatalogError::AlreadyExists { .. }) => {
            if catalog.read_document(kind, id)? == bytes {
                Ok(())
            } else {
                Err(error)
            }
        }
        written => written,
    }
}

/// The step of a failure of the writer, which checks the documents step 6 already wrote,
/// writes the manifest (step 7), then moves the pointer (step 8): a failure that is not the
/// pointer's is the manifest's.
fn written_at(error: &CatalogError) -> PublicationStep {
    match error {
        CatalogError::Conflict { .. }
        | CatalogError::MalformedPointer { .. }
        | CatalogError::MalformedPending { .. } => PublicationStep::Pointer,
        CatalogError::AlreadyExists { key }
        | CatalogError::NotFound { key }
        | CatalogError::Port { key, .. } => {
            if key.ends_with("latest") {
                PublicationStep::Pointer
            } else {
                PublicationStep::Manifest
            }
        }
    }
}
