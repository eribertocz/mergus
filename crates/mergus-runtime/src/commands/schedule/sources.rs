//! The check of a `source` trigger through the ports of the binary (MG-REQ-0733.4): the
//! ops zone the load registry lies in, and the source attached through its care
//! (MG-REQ-0429), as an extraction attaches it.

use std::path::Path;
use std::sync::Arc;

use mergus_load::{CatalogSecrets, ListedFile, SourceCheck, TriggerCheck, check_source};
use mergus_ports::real::RealClock;
use mergus_project::{Configuration, Source};
use mergus_source::{AttachedSource, SourceCare};

use crate::commands::care::attach;
use crate::commands::ports::Ports;

/// Checks `source` of the project at `root`, seen by `configuration`, whose previous firing
/// listed `previous`.
pub fn check(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
    source: &str,
    previous: &[ListedFile],
) -> SourceCheck {
    let Some(database) = ports.database else {
        return SourceCheck::Failed(
            "no DuckDB is available: there is no user cache directory for its extensions"
                .to_owned(),
        );
    };
    let secrets = CatalogSecrets {
        environment: ports.environment,
        keychain: ports.keychain,
        // The DuckLake adapter of ops reads its clock only to expire snapshots, which a
        // check never does.
        clock: Arc::new(RealClock::new()),
        witness: ports.witness,
    };
    let trigger = TriggerCheck {
        database,
        files: ports.files,
        secrets: &secrets,
        root,
        configuration,
    };
    let mut attach_source = |source: &Source| -> Result<AttachedSource, String> {
        let care = SourceCare::of(source, ports.env);
        match attach(ports, ports.database, (root, source, &care)) {
            Ok(Some(attached)) => Ok(attached),
            Ok(None) => Err(format!("source `{}` cannot be attached", source.name)),
            Err(diagnostic) => Err(diagnostic.message),
        }
    };
    check_source(&trigger, source, previous, &mut attach_source)
}
