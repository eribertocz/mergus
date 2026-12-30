//! What the steps of a read project may name (MG-REQ-0373).

use std::path::Path;

use mergus_project::{Macros, ReadProject, Seeds, read_configuration, read_layout};

use crate::reuse::{ROOT, project};

#[test]
fn mg_req_0373_a_read_project_knows_its_models_and_its_raw_tables() {
    let files = project(&[
        ("code/project.toml", b"name = \"sales\"\n"),
        (
            "code/sources/erp.toml",
            b"kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\
              [tables.sales]\nkey = \"id\"\n",
        ),
        ("code/models/stg_orders.sql", b"SELECT 1 AS id"),
    ])
    .unwrap();
    let root = Path::new(ROOT);
    let read = ReadProject {
        root: root.to_path_buf(),
        layout: read_layout(&files, root).unwrap(),
        configuration: read_configuration(&files, root).unwrap(),
        models: Vec::new(),
        macros: Macros::default(),
        seeds: Seeds::default(),
        python_read: false,
        warnings: Vec::new(),
    };
    let known = read.known();
    assert!(known.resolves("", "", "stg_orders"));
    assert!(known.resolves("", "raw", "erp__sales"));
    assert!(!known.resolves("", "", "elsewhere"));
}
