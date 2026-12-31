//! Opening the store for the inputs of a run.

use std::collections::BTreeMap;
use std::sync::Arc;

use mergus_contracts::{Text, Told};
use mergus_plan::StepFailure;
use mergus_ports::{Clock, Environment, Keychain, Writer};
use mergus_security::{PiiDecisions, PiiKey, Witness, run_pii_key};
use mergus_source::check_pii;

use super::loading::{Attach, InputStores, Loadable, RawLoads, Wanted};
use super::{InputError, InputPorts};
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
    /// Who the versions of the store say wrote them (MG-REQ-0552.1).
    pub writer: Option<&'a Writer>,
}

impl<'a> RawLoads<'a> {
    /// The loads of the tables and seeds `wanted` of `project`: opens the store at its latest version and prepares them as
    /// [`RawLoads::with_stores`] does.
    ///
    /// What is wrong in one connection stops that connection alone, before its source is read
    /// (MG-REQ-0756.3): what `stopped` says of it, a `[pii]` key that names no declared table, or
    /// that blocks or pseudonymizes a key, incremental or delete column or a column of a source
    /// not copied into raw (MG-REQ-1031), and a decision that pseudonymizes when the key is missing
    /// or too short (MG-REQ-1033.1).
    ///
    /// # Errors
    ///
    /// - [`InputError::Source`] when a file of a connection cannot be read again;
    /// - [`InputError::Secret`] when the secret of a catalog in PostgreSQL does not resolve;
    /// - [`InputError::Raw`] when the store cannot be opened or its version read.
    pub fn open(
        ports: &InputPorts<'a>,
        secrets: &CatalogSecrets<'a>,
        project: Loadable<'a>,
        (wanted, mut stopped): (Wanted<'_>, BTreeMap<String, StepFailure>),
        attach: Box<Attach<'a>>,
    ) -> Result<Self, InputError> {
        let configuration = project.configuration;
        let failure = |code: Option<&'static str>, message: Text| StepFailure {
            rule: None,
            name: "sources".to_owned(),
            code,
            message,
        };
        // MG-REQ-1031: the decisions are valid, and the key resolved once, before any
        // source is read (MG-REQ-1033.1).
        let problems = check_pii(ports.files, project.root, configuration)
            .map_err(|error| InputError::Source(failure(error.code(), error.text())))?;
        for problem in &problems {
            let source = configuration.sources.iter();
            for source in source.filter(|source| source.file.path == problem.path()) {
                let error = || failure(Some(problem.code()), problem.text());
                stopped.entry(source.name.clone()).or_insert_with(error);
            }
        }
        let pii_key = run_pii_key(
            ports.environment,
            &configuration.sources,
            secrets.environment,
            secrets.keychain,
        );
        let pii_key = pii_key.unwrap_or_else(|error| {
            let sources = configuration.sources.iter();
            let needing = sources.filter(|it| PiiDecisions::of(it).needs_key(ports.environment));
            for source in needing {
                let error = || failure(Some(error.code()), error.text());
                stopped.entry(source.name.clone()).or_insert_with(error);
            }
            None
        });
        let stores = stores(ports, secrets, project, (pii_key, stopped))?;
        Self::with_stores(ports, project, wanted, stores, attach)
    }
}

/// The store opened at its latest version, with the key of pseudonyms.
fn stores<'a>(
    ports: &InputPorts<'a>,
    secrets: &CatalogSecrets<'a>,
    project: Loadable<'_>,
    (pii_key, stopped): (Option<PiiKey>, BTreeMap<String, StepFailure>),
) -> Result<InputStores<'a>, InputError> {
    let store = store_of(project.configuration, project.root, secrets, ports.files)?;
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
        stopped,
    })
}
