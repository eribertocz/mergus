//! Steps 6 to 8 of stage 6: the catalog documents are stored, then the manifest is checked,
//! sealed and written, and the pointer moves (MG-REQ-0901).

use mergus_catalog::{CatalogError, CatalogStore, DocumentId, DocumentKind, Publication};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::{Text, text};
use mergus_security::{INV_06, Witness};

use super::error::{PublicationStep, PublishError};
use super::record::Ending;
use super::stage::Documents;

/// Steps 7 and 8: seals `manifest`, which follows the one whose hash is `previous`, writes it and
/// moves the pointer through the writer of `mergus-catalog`.
pub(super) fn write_manifest(
    ending: &Ending<'_>,
    documents: &Documents,
    manifest: MergusManifest,
    previous: Option<&str>,
) -> Result<(), PublishError> {
    let sealed = mergus_catalog::seal(manifest, previous)
        .map_err(PublishError::chain(PublicationStep::Manifest))?;
    // MG-REQ-0734.3 and .6: a run that lost its lease stops before the pointer moves.
    if let Some(lease) = ending.lease {
        lease
            .renew_before_move()
            .map_err(|error| PublishError::Lease(Box::new(error)))?;
    }
    let publication = Publication {
        schema: documents.schema.as_deref(),
        state: &documents.state,
        manifest: &sealed,
        moved_at: ending.clock.now(),
        clock: ending.clock,
    };
    ending
        .catalog
        .publish(&publication)
        .map_err(|source| PublishError::Catalog {
            step: written_at(&source),
            source,
        })
}

/// Step 6: stores the new `catalog_schema`, then the `catalog_state`. A document already
/// stored with the same bytes is kept: the command that began the publication wrote it before it
/// stopped.
pub(super) fn write_documents(
    catalog: &CatalogStore<'_>,
    documents: &Documents,
) -> Result<(), PublishError> {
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

/// INV-06 asserted at runtime (MG-REQ-0145): `bytes`, about to be written as `output`,
/// hold no secret value `witness` saw. A violation is an internal error, and nothing is
/// published.
pub(super) fn check_secrets(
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
