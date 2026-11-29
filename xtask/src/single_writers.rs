//! MG-REQ-0122: only the adapter crates write to storage, and only `mergus-catalog` writes
//! catalog documents and moves the environment pointer.
//!
//! The check reads the library code of each member, the Rust files under its `src`
//! directory. The `tests` directories are not read: their fakes write no storage. The
//! `#[cfg(test)]` modules under `src` are read like the rest of the library code.
//!
//! - A member writes storage when its library code implements `StorageAdapter`, the
//!   contract through which storage is written. Whitespace is ignored, so an `impl` that
//!   rustfmt wrapped onto two lines is found.
//! - A member writes catalog documents or moves the pointer when its library code names
//!   their location ([`LOCATIONS`]): the catalog root, as a string that starts with
//!   `catalog/` or as the argument of `join`; the directory `manifests`; or the directory
//!   `envs`, which holds the pointer `envs/<environment>/latest` and the rollback markers.
//!   The string `catalog` alone is not matched, because it is also a configuration key.
//!
//! The check matches text: a location built another way, such as from a variable, is not
//! found.

use std::path::{Path, PathBuf};

use crate::failure::Failure;
use crate::metadata::Workspace;
use crate::workspace;

/// The only member that writes catalog documents and moves the pointer. It may not exist
/// yet; the check passes then.
const CATALOG: &str = "mergus-catalog";

/// The adapter contract crate; the adapters are named after it, `mergus-adapter-<name>`.
const ADAPTER: &str = "mergus-adapter";

/// What a type that writes storage names once whitespace is removed, built in two parts so
/// that this file does not name it.
const IMPLEMENTS: &str = concat!("StorageAdapter", "for");

/// What a member that writes catalog documents names, each built in two parts so that this
/// file does not name them.
const LOCATIONS: [&str; 6] = [
    concat!("\"catalog", "/"),
    concat!("join(\"cat", "alog\")"),
    concat!("\"manif", "ests/"),
    concat!("\"manif", "ests\""),
    concat!("\"en", "vs/"),
    concat!("\"en", "vs\""),
];

/// Lists every member other than the adapter crates whose library code implements
/// `StorageAdapter`, and every member other than [`CATALOG`] whose library code names the
/// location of the catalog documents.
///
/// # Errors
///
/// Fails if a directory or a Rust file of a member cannot be read.
pub(crate) fn problems(workspace: &Workspace) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    for member in &workspace.members {
        for file in library_files(&member.dir.join("src"))? {
            let text = workspace::read(&file)?;
            let shown = workspace.show(&file);
            let compact: String = text.split_whitespace().collect();
            if !is_adapter(&member.name) && compact.contains(IMPLEMENTS) {
                problems.push(format!(
                    "MG-REQ-0122: `{shown}` implements `StorageAdapter`"
                ));
            }
            let names_location = LOCATIONS.iter().any(|location| text.contains(location));
            if member.name != CATALOG && names_location {
                problems.push(format!(
                    "MG-REQ-0122: `{shown}` names the catalog documents"
                ));
            }
        }
    }
    problems.sort();
    Ok(problems)
}

/// Whether `name` is the adapter contract crate or an adapter crate.
fn is_adapter(name: &str) -> bool {
    name.strip_prefix(ADAPTER)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

/// Lists the `.rs` files under `dir`, sorted by path, or none when `dir` does not exist.
/// It skips the directories of other packages.
///
/// # Errors
///
/// Fails if a directory cannot be read.
fn library_files(dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let mut files = Vec::new();
    if !dir.is_dir() {
        return Ok(files);
    }
    for path in workspace::sorted_entries(dir)? {
        if path.is_dir() {
            if !path.join("Cargo.toml").is_file() {
                files.extend(library_files(&path)?);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::problems;
    use crate::metadata;
    use crate::workspace;

    #[test]
    fn mg_req_0122_only_adapters_and_catalog_write() {
        let root = workspace::root().unwrap();
        let workspace = metadata::read(&root).unwrap();
        assert_eq!(problems(&workspace).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn mg_req_0122_writes_outside_adapters_and_catalog_fail() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/single-writers");
        let workspace = metadata::read(&dir).unwrap();
        assert_eq!(
            problems(&workspace).unwrap(),
            [
                "MG-REQ-0122: `crates/mergus-adapter/src/lib.rs` names the catalog documents",
                "MG-REQ-0122: `crates/mergus-cli/src/lib.rs` names the catalog documents",
                "MG-REQ-0122: `crates/mergus-ops/src/lib.rs` names the catalog documents",
                "MG-REQ-0122: `crates/mergus-quality/src/lib.rs` names the catalog documents",
                "MG-REQ-0122: `crates/mergus-runtime/src/lib.rs` implements `StorageAdapter`",
                "MG-REQ-0122: `crates/mergus-runtime/src/wrapped.rs` implements `StorageAdapter`",
            ]
        );
    }
}
