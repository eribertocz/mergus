//! MG-REQ-1355: which files a command reads once.

use std::path::Path;

use crate::commands::project::is_project_file;

/// Only the texts of the project are read once: not its data, nor what Mergus writes.
#[test]
fn mg_req_1355_the_files_read_once() {
    let once = |path: &str| is_project_file(Path::new(path));
    for path in ["p/project.toml", "p/models/a.sql", "p/models/b.py"] {
        assert!(once(path), "{path}");
    }
    for path in [
        "p/data/a.csv",
        "p/toml",
        "p/.mergus/work/a.sql",
        "p/.mergus/x",
    ] {
        assert!(!once(path), "{path}");
    }
}
