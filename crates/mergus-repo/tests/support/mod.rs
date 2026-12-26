//! The folders and the Git repositories the tests make. The tests of `xtask` include this file
//! too, where `crate::revision` is the same module.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::revision::text;

#[path = "../../../mergus-ports/tests/scratch/folders.rs"]
mod folders;

/// Creates an empty temporary directory unique to `name`, removed when the test that asks
/// for it ends, also when it fails.
pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mergus-xtask-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    folders::remove_at_the_end(dir.clone(), remove);
    dir
}

fn remove(dir: &Path) -> Result<(), String> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// A new repository with one commit that holds `files`, each a path and its text.
pub(crate) fn repository(name: &str, files: &[(&str, &str)]) -> PathBuf {
    // Two tests that run at once may use one helper, and so one name.
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let root = scratch(&format!("{name}-{count}"));
    text(&root, &["init", "--quiet"]).unwrap();
    commit(&root, files);
    root
}

/// Writes `files` in the repository `root` and commits everything.
pub(crate) fn commit(root: &Path, files: &[(&str, &str)]) {
    for (path, contents) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    text(root, &["add", "--all"]).unwrap();
    let identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"];
    let mut args = identity.to_vec();
    args.extend(["-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "x"]);
    text(root, &args).unwrap();
}
