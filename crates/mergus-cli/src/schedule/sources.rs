//! The check of a `source` trigger (MG-REQ-0733.4).

use std::path::Path;

use mergus_project::Configuration;
use mergus_runtime::{ListedFile, SourceCheck};

use crate::run::Ports;

/// Checks `source` of the project at `root`, seen by `configuration`, whose previous firing
/// listed `previous`.
pub(crate) fn check(
    _ports: &Ports<'_>,
    _root: &Path,
    _configuration: &Configuration,
    _source: &str,
    _previous: &[ListedFile],
) -> SourceCheck {
    SourceCheck::Quiet
}
