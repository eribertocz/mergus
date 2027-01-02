//! The secret references of the files of a project (MG-REQ-1008).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{ConfigKind, SecretUse, secret_references};

use crate::UpkeepError;

/// Every secret reference of the project at `root`: those of `project.toml`, then those of each
/// source file in order. A file that is not UTF-8 holds none: stage 1 reports it.
///
/// # Errors
///
/// Fails with [`UpkeepError::Unreadable`] when a file cannot be read.
pub fn references(files: &dyn FileSystem, root: &Path) -> Result<Vec<SecretUse>, UpkeepError> {
    let mut found = vec![("code/project.toml".to_owned(), ConfigKind::Project)];
    let sources = root.join("code/sources");
    if files
        .exists(&sources)
        .map_err(|error| UpkeepError::unreadable(&sources, error.text()))?
    {
        let entries = files
            .list_dir(&sources)
            .map_err(|error| UpkeepError::unreadable(&sources, error.text()))?;
        for entry in entries {
            if entry
                .extension()
                .is_some_and(|extension| extension == "toml")
                && let Some(name) = entry.file_name().and_then(|name| name.to_str())
            {
                found.push((format!("code/sources/{name}"), ConfigKind::Source));
            }
        }
    }
    let mut read = Vec::new();
    for (path, kind) in found {
        let full = root.join(&path);
        let bytes = files
            .read(&full)
            .map_err(|error| UpkeepError::unreadable(&full, error.text()))?;
        if let Ok(text) = String::from_utf8(bytes) {
            read.extend(secret_references(kind, &path, &text));
        }
    }
    Ok(read)
}
