//! The check of a `source` trigger through the ports of the binary (MG-REQ-0733.4): the
//! ops zone the load registry lies in, and the source attached through its care
//! (MG-REQ-0429), as an extraction attaches it.

use mergus_contracts::{Text, text};
use std::path::Path;

use mergus_cycle::attach_source;
use mergus_load::{ListedFile, SourceCheck, TriggerCheck, check_source};
use mergus_project::{Configuration, Source};
use mergus_source::{AttachedSource, SourceCare};

use crate::commands::ports::Ports;

/// Checks `source` of the project at `root`, seen by `configuration`, whose previous firing
/// listed `previous`.
pub(crate) fn check(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
    source: &str,
    previous: &[ListedFile],
) -> SourceCheck {
    let Some(database) = ports.database else {
        return SourceCheck::Failed(text!("runtime-no-duckdb"));
    };
    let cycle = ports.cycle();
    let secrets = cycle.catalog_secrets();
    let trigger = TriggerCheck {
        database,
        files: ports.files,
        secrets: &secrets,
        root,
        configuration,
    };
    let mut attach = |source: &Source| -> Result<AttachedSource, Text> {
        let care = SourceCare::of(source, ports.env);
        match attach_source(&cycle, ports.database, (root, source, &care)) {
            Ok(Some(attached)) => Ok(attached),
            Ok(None) => Err(text!("runtime-source-not-attached", source = &source.name)),
            Err(diagnostic) => Err(diagnostic.message),
        }
    };
    check_source(&trigger, source, previous, &mut attach)
}
