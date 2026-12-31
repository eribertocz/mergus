//! Opening the store for the inputs of a run.

use std::sync::Arc;

use mergus_plan::{Plan, StepFailure};
use mergus_ports::{Clock, Environment, Keychain};
use mergus_project::ReadProject;
use mergus_security::{PiiKey, Witness, run_pii_key};
use mergus_source::check_pii;

use super::{Attach, InputError, InputPorts, InputStores, RunInputs, planned};
use crate::{RawError, open_store, store_of};

/// What opening the catalogs needs besides [`InputPorts`].
#[derive(Clone)]
pub struct CatalogSecrets<'a> {
    /// The environment the secrets of a catalog in PostgreSQL resolve from first (MG-REQ-1001).
    pub environment: &'a dyn Environment,
    /// The keychain they resolve from next.
    pub keychain: &'a dyn Keychain,
    /// The clock of the DuckLake adapters.
    pub clock: Arc<dyn Clock>,
    /// The witness of the secret values the process read, which checks every mark written
    /// (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
}

impl<'a> RunInputs<'a> {
    /// The inputs of `plan`, the entry point of a run: when the plan reads a raw table or a
    /// seed, opens the store at its latest version, then
    /// prepares it as [`RunInputs::with_stores`] does. A plan that reads none opens
    /// nothing.
    ///
    /// # Errors
    ///
    /// - [`InputError::Pii`] when a `[pii]` key names no declared table, or blocks or
    ///   pseudonymizes a key, incremental or delete column or a column of a source not
    ///   copied into raw;
    /// - [`InputError::PiiKey`] when a decision pseudonymizes and `pii_key` is missing or too
    ///   short, before any source is read (MG-REQ-1033.1);
    /// - [`InputError::Secret`] when the secret of a catalog in PostgreSQL does not resolve;
    /// - [`InputError::Raw`] when the store cannot be opened or its version read;
    /// - [`InputError::Source`] when a source cannot be attached or described.
    pub fn open(
        ports: &InputPorts<'a>,
        secrets: &CatalogSecrets<'a>,
        project: &'a ReadProject,
        plan: &Plan,
        attach: &mut Attach<'_>,
    ) -> Result<Self, InputError> {
        if planned(project, plan).is_empty() {
            return Ok(Self::none());
        }
        // MG-REQ-1031: the decisions are valid, and the key resolved once, before any
        // source is read (MG-REQ-1033.1).
        let problems =
            check_pii(ports.files, &project.root, &project.configuration).map_err(|error| {
                InputError::Source(StepFailure {
                    rule: None,
                    name: "sources".to_owned(),
                    code: error.code(),
                    message: error.text(),
                })
            })?;
        if let Some(problem) = problems.into_iter().next() {
            return Err(InputError::Pii(Box::new(problem)));
        }
        let pii_key = run_pii_key(
            ports.environment,
            &project.configuration.sources,
            secrets.environment,
            secrets.keychain,
        )
        .map_err(InputError::PiiKey)?;
        let stores = stores(ports, secrets, project, pii_key)?;
        Self::with_stores(ports, project, plan, stores, attach)
    }
}

/// The store opened at its latest version, with the key of pseudonyms.
fn stores<'a>(
    ports: &InputPorts<'a>,
    secrets: &CatalogSecrets<'a>,
    project: &ReadProject,
    pii_key: Option<PiiKey>,
) -> Result<InputStores<'a>, InputError> {
    let store = store_of(&project.configuration, &project.root, secrets, ports.files)?;
    let clock = Arc::clone(&secrets.clock);
    let store = open_store(ports.database, ports.files, &store, clock).map_err(InputError::Raw)?;
    let version = store
        .latest()
        .map_err(|error| InputError::Raw(RawError::Storage(error)))?;
    Ok(InputStores {
        store: Box::new(store),
        version,
        pii_key,
        witness: secrets.witness,
    })
}
