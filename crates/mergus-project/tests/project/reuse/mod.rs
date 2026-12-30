//! Tests of seeds (MG-REQ-0645, MG-REQ-0646).

mod seeds;

use std::path::Path;

use mergus_ports::{FileSystem, PortError};
use mergus_sim::SimFileSystem;

/// The root of every project of these tests.
pub(crate) const ROOT: &str = "/project";

/// A simulated project holding `files`, given relative to the root.
pub(crate) fn project(files: &[(&str, &[u8])]) -> Result<SimFileSystem, PortError> {
    let fs = SimFileSystem::new();
    for (path, contents) in files {
        let path = Path::new(ROOT).join(path);
        if let Some(parent) = path.parent() {
            fs.create_dir_all(parent)?;
        }
        fs.write(&path, contents)?;
    }
    Ok(fs)
}
