//! MG-REQ-0751: a project without a semantic model publishes with the real binary on a machine
//! without Menura, Rust or network; only the `ducklake` extension is cached.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogStore, DocumentId, DocumentKind};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::validate_manifest;
use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand};
use serde_json::Value;

use crate::support::{declare, has_extensions, new_project, published_in, write};
use mergus_sim::WrittenModel;

/// The line a person reads of a project without metrics (MG-REQ-0751.5).
const SAID: &str = "This project has no metrics";

/// Runs `mergus <args>` in `root` where no program is on `PATH` and no host is reached: its exit
/// code, standard output and standard error.
fn alone(root: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let nothing = root.join("..").join("nothing");
    RealFileSystem.create_dir_all(&nothing).unwrap();
    let mut env = vec![("PATH".to_owned(), nothing.display().to_string())];
    // Nothing listens on port 1.
    for name in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
        env.push((name.to_owned(), "http://127.0.0.1:1".to_owned()));
    }
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env,
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (output.code, text(&output.stdout), text(&output.stderr))
}

/// A project with one CSV file and one gold model, and no `ossie/`.
fn project(name: &str) -> PathBuf {
    let root = new_project(name);
    write(
        &root.join("code/project.toml"),
        "name = \"shop\"\n\n[seeds.codes]\ncolumns = { id = \"BIGINT\", name = \"VARCHAR\" }\n",
    );
    RealFileSystem
        .remove_dir_all(&root.join("code/seeds"))
        .unwrap();
    write(
        &root.join("code/seeds").join("codes.csv"),
        "id,name\n1,a\n2,b\n",
    );
    let (seed, columns) = ("raw.seed__codes", ["id: int64", "name: string"]);
    let codes = "SELECT id, name FROM seed__codes\n";
    let codes = WrittenModel::sql("gold.sales.codes", &[seed], &columns, codes);
    declare(&root, &[WrittenModel::external(seed, &columns), codes]);
    root
}

/// The current manifest of `prod` in the gold of `root`, as it is stored and read, with its
/// `catalog_state`.
fn published(root: &Path) -> (Value, MergusManifest, Value) {
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let id = catalog.latest("prod").unwrap().expect("nothing published");
    let stored: Value = serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap();
    let manifest: MergusManifest = serde_json::from_value(stored.clone()).unwrap();
    validate_manifest(&manifest).unwrap();
    let state = DocumentId {
        origin: manifest.state_document_id.origin.clone(),
        snapshot: manifest.state_document_id.snapshot.clone(),
    };
    let state = catalog.read_document(DocumentKind::State, &state).unwrap();
    (stored, manifest, serde_json::from_slice(&state).unwrap())
}

#[test]
fn mg_req_0751_project_without_metrics_publishes() {
    if !has_extensions() {
        return;
    }
    let root = project("no-metrics");
    let (code, stdout, stderr) = alone(&root, &["plan"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains(SAID), "{stdout}");
    let (code, stdout, stderr) = alone(&root, &["run"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    assert_eq!(stdout.matches(SAID).count(), 1, "{stdout}");
    assert!(!stderr.contains("warning"), "{stderr}");

    let (stored, manifest, state) = published(&root);
    assert_eq!(stored["contract_version"], 2);
    assert_eq!(stored.get("model_hash"), None);
    assert_eq!(manifest.tables[0].row_count, Some(2));
    assert_eq!(state["integrity"], Value::Null, "{state}");
    assert_eq!(state["summaries"], Value::Null, "{state}");

    let (code, stdout, stderr) = alone(&root, &["status"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains(SAID), "{stdout}");

    // An empty `ossie/` is no model, and the next manifest follows the first in one chain.
    RealFileSystem
        .create_dir_all(&root.join("code/ossie"))
        .unwrap();
    write(&root.join("code/seeds").join("codes.csv"), "id,name\n1,a\n");
    let (code, stdout, stderr) = alone(&root, &["run"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    let (_, second, _) = published(&root);
    assert_eq!(second.previous_manifest_id, Some(manifest.manifest_id));

    // A model half set up stops the run (MG-REQ-0751.3).
    write(&root.join("code/ossie").join("shop.yaml"), "version: 1\n");
    let (code, _, stderr) = alone(&root, &["run"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("MG-0710"), "{stderr}");
}
