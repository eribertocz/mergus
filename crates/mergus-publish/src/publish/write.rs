//! Steps 6 to 8 of stage 6: the catalog documents are stored, then the manifest is checked,
//! sealed and written, and the pointer moves (MG-REQ-0901).

use mergus_adapter::VersionRef;
use mergus_catalog::{
    CatalogError, CatalogStore, DocumentId, DocumentKind, ManifestId, Publication,
};
use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_contracts::{Text, text};
use mergus_ports::Timestamp;
use mergus_security::{INV_06, Witness};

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
    /// The `published_at` of the manifest, at which the health of its tables was judged
    /// (MG-REQ-1121.3).
    pub(super) now: Timestamp,
}

/// Steps 7 and 8: checks that the manifest is complete (INV-01), seals it, writes it and
/// moves the pointer through the writer of `mergus-catalog`.
pub(super) fn write_manifest(stage: &Stage6<'_>, body: Body<'_>) -> Result<(), PublishError> {
    let Body {
        manifest_id,
        previous,
        documents,
        tables,
        expected,
        version,
        now,
    } = body;
    let manifest = manifest(stage, manifest_id, previous, documents, tables, now)?;
    check_complete(&manifest, (expected, &stage.copied), version)?;
    let sealed = mergus_catalog::seal(manifest, previous.map(Previous::hash))
        .map_err(PublishError::chain(PublicationStep::Manifest))?;
    check_secrets(stage.witness, text!("publish-the-manifest"), sealed.bytes())?;
    // MG-REQ-0734.3 and .6: a run that lost its lease stops before the pointer moves.
    if let Some(lease) = stage.lease {
        lease
            .renew_before_move()
            .map_err(|error| PublishError::Lease(Box::new(error)))?;
    }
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
/// stored with the same bytes is kept: a publication that changed nothing keeps the previous
/// snapshot (MG-REQ-0211.2).
pub(super) fn write_documents(
    catalog: &CatalogStore<'_>,
    witness: Option<&Witness>,
    documents: &Documents,
) -> Result<(), PublishError> {
    if let Some(schema) = &documents.schema {
        check_secrets(
            witness,
            text!("publish-the-document", document = "catalog_schema"),
            schema,
        )?;
    }
    let state = text!("publish-the-document", document = "catalog_state");
    check_secrets(witness, state, &documents.state)?;
    let failed = PublishError::catalog(PublicationStep::Documents);
    if let Some(schema) = &documents.schema {
        keep(
            catalog,
            DocumentKind::Schema,
            &documents.schema_document_id,
            schema,
        )
        .map_err(&failed)?;
    }
    keep(
        catalog,
        DocumentKind::State,
        &documents.state_document_id,
        &documents.state,
    )
    .map_err(failed)
}

/// Whether each document of `documents` is the one stored under its identifier, or none is
/// stored there (MG-REQ-0211.2).
pub(super) fn fits(
    catalog: &CatalogStore<'_>,
    documents: &Documents,
) -> Result<bool, PublishError> {
    let schema = documents.schema.as_deref();
    let schema = schema.map(|bytes| (DocumentKind::Schema, &documents.schema_document_id, bytes));
    let state = documents.state.as_slice();
    let state = (DocumentKind::State, &documents.state_document_id, state);
    for (kind, id, bytes) in schema.into_iter().chain([state]) {
        match catalog.read_document(kind, id) {
            Ok(stored) if stored != bytes => return Ok(false),
            Ok(_) | Err(CatalogError::NotFound { .. }) => {}
            Err(error) => return Err(PublishError::catalog(PublicationStep::Documents)(error)),
        }
    }
    Ok(true)
}

/// INV-06 asserted at runtime (MG-REQ-0145): `bytes`, about to be written as `output`,
/// hold no secret value `witness` saw. A violation is an internal error, and nothing is
/// published.
fn check_secrets(
    witness: Option<&Witness>,
    output: Text,
    bytes: &[u8],
) -> Result<(), PublishError> {
    match witness.map(|witness| witness.check(&output, bytes)) {
        Some(Err(leak)) => Err(PublishError::Invariant {
            invariant: INV_06,
            reason: text!("publish-holds-secret", output = &leak.output),
        }),
        _ => Ok(()),
    }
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
        | CatalogError::MalformedPending { .. }
        | CatalogError::MalformedWithdrawal { .. }
        | CatalogError::StateVersion { .. }
        | CatalogError::MalformedStateVersion { .. } => PublicationStep::Pointer,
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
