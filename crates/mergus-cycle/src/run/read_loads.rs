//! The part of a project that its loads read, whatever its models are (MG-REQ-0756).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{
    Layout, LayoutError, ProjectError, ReadProject, Seeds, read_loadable, read_seeds,
};

use super::read::{ReadError, invalid};

/// Reads the project at `root` without its models: its configuration, whose connections with an
/// error are left out, and its seeds. Returns also what is wrong in each of those connections, by
/// its name, and in the seeds, by an empty one: an error of one stops it alone (MG-REQ-0756.3).
///
/// # Errors
///
/// Fails with [`ReadError::Invalid`] for the errors of `project.toml`, which stop every load, and
/// with [`ReadError::Unreadable`] when a port fails.
pub fn read_loads(
    files: &dyn FileSystem,
    root: &Path,
) -> Result<(ReadProject, BTreeMap<String, Vec<ProjectError>>), ReadError> {
    let failed = |error| match error {
        LayoutError::Invalid(problems) => invalid(problems),
        error => ReadError::Unreadable(error),
    };
    let found = read_loadable(files, root).map_err(failed)?;
    let mut broken = found.broken;
    let seeds = read_seeds(files, root, &found.configuration).map_err(failed)?;
    if !seeds.problems.is_empty() {
        broken.insert(String::new(), seeds.problems);
    }
    let read = ReadProject {
        root: root.to_path_buf(),
        layout: Layout {
            models: Vec::new(),
            declarations: Vec::new(),
        },
        configuration: found.configuration,
        models: Vec::new(),
        seeds: Seeds {
            problems: Vec::new(),
            ..seeds
        },
        python_read: false,
        warnings: Vec::new(),
    };
    Ok((read, broken))
}
