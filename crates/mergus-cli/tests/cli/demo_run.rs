//! MG-REQ-1302: `mergus init --demo` creates a project whose sample data the real binary
//! extracts, transforms and publishes, and whose published catalog Menura validates, in under
//! 60 seconds. Menura is the `menura` program on `PATH`, which CI installs (MG-REQ-0299.3).
//! The test skips when the DuckDB extensions are not cached and cannot be downloaded, or when
//! Menura is missing, and `CI` is unset; in CI it fails instead.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::support::published_in;
use mergus_catalog::{CatalogStore, DocumentId, DocumentKind};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_menura::Menura;
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    Clock, Database, DatabaseLocation, Environment, Extension, FileSystem, PortError, Process,
    ProcessCommand,
};
use serde_json::Value;

/// The time the demo must take at most, from `init` to the published catalog.
const LIMIT: Duration = Duration::from_secs(60);

/// Whether the DuckDB extensions a run loads are cached or can be downloaded, and Menura is
/// on `PATH`. `false` skips the test, unless `CI` is set: then it fails.
fn ready() -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!ci, "no user cache directory in CI");
        return false;
    };
    let database = RealDatabase::new(&cache_dir);
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    for extension in [Extension::DuckLake, Extension::Httpfs] {
        match session.load_extension(extension) {
            Ok(()) => {}
            Err(PortError::ExtensionUnavailable { .. }) if !ci => return false,
            Err(error) => panic!("the DuckDB extension `{}`: {error}", extension.name()),
        }
    }
    let menura = ProcessCommand {
        program: "menura".to_owned(),
        args: Vec::new(),
        current_dir: None,
        env: Vec::new(),
        clear_env: false,
    };
    let found = !matches!(RealProcess.run(&menura), Err(PortError::NotFound(_)));
    assert!(found || !ci, "Menura is not on PATH in CI");
    found
}

/// A new, empty project folder, under the target directory of the tests.
fn folder() -> PathBuf {
    let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-cli-demo").join("demo");
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

/// Runs the real binary with `args` in `root`: its exit code, standard output and error.
fn mergus(root: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    mergus_with(root, args, Vec::new())
}

/// Runs the real binary as [`mergus`], with the variables `env` over its own.
fn mergus_with(
    root: &Path,
    args: &[&str],
    env: Vec<(String, String)>,
) -> (Option<i32>, String, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env,
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    (
        output.code,
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The manifest the pointer of `prod` names in the gold of `root`, and the file of its
/// `catalog_schema`, written to `root`.
fn published(root: &Path) -> (MergusManifest, PathBuf) {
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let id = catalog
        .latest("prod")
        .unwrap()
        .expect("a manifest is published");
    let manifest: MergusManifest =
        serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap();
    let schema_id = DocumentId {
        origin: manifest.schema_document_id.origin.clone(),
        snapshot: manifest.schema_document_id.snapshot.clone(),
    };
    let bytes = catalog
        .read_document(DocumentKind::Schema, &schema_id)
        .unwrap();
    let path = root.join("published_schema.json");
    RealFileSystem.write(&path, &bytes).unwrap();
    (manifest, path)
}

/// The model and the rows of each `step_finished` event of the events `stdout`.
fn steps(stdout: &str) -> Vec<(String, Value)> {
    stdout
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|event| event["type"] == "step_finished")
        .map(|event| {
            (
                event["model"].as_str().unwrap().to_owned(),
                event["rows"].clone(),
            )
        })
        .collect()
}

#[test]
fn mg_req_1302_demo_runs_end_to_end() {
    if !ready() {
        return;
    }
    let root = folder();
    let clock = RealClock::new();
    let start = clock.monotonic();
    let (code, _, stderr) = mergus(&root, &["init", "--demo", "--yes"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (code, stdout, stderr) = mergus(&root, &["run", "--json"]);
    let elapsed = clock.monotonic().elapsed().saturating_sub(start.elapsed());
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");

    let step = |model: &str| (model.to_owned(), Value::from(1000));
    assert_eq!(
        steps(&stdout),
        [step("intermediate.orders"), step("gold.sales.orders")]
    );

    let (manifest, schema) = published(&root);
    let told: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|event| event["type"] == "published")
        .map(|event| event["manifest_id"].clone())
        .collect();
    assert_eq!(told, [Value::from(manifest.manifest_id.to_string())]);
    let orders = manifest
        .tables
        .iter()
        .find(|table| table.name == "gold.sales.orders");
    assert_eq!(orders.and_then(|table| table.row_count), Some(1000));

    // The published catalog validates against the demo's Ossie model.
    let model = root.join("code/ossie").join("shop.yaml");
    let report = Menura::new(&RealProcess, &RealEnvironment)
        .validate(&model, &schema)
        .unwrap();
    assert!(report.blocking(None).is_empty(), "{report:?}");

    assert!(elapsed < LIMIT, "the demo took {elapsed:?}");
}

/// MG-REQ-0221: with no Menura and no Rust on `PATH`, `mergus run` downloads the pinned release,
/// verifies it and publishes the demo, on each system CI runs. It needs the host of the release,
/// so it runs in CI, and skips where `MERGUS_NO_DOWNLOAD` forbids it.
#[test]
fn mg_req_0221_the_demo_publishes_with_the_menura_it_downloads() {
    let has = |name: &str| RealEnvironment.var(name).is_some();
    if !has("CI") || has("MERGUS_NO_DOWNLOAD") || !ready() {
        return;
    }
    let root = folder();
    let nothing = root.join("..").join("nothing");
    RealFileSystem.create_dir_all(&nothing).unwrap();
    let env = || vec![("PATH".to_owned(), nothing.display().to_string())];
    let toml = root.join("code/project.toml");
    let (code, _, stderr) = mergus_with(&root, &["init", "--demo", "--yes"], env());
    assert_eq!(code, Some(0), "{stderr}");
    // A cache of its own, so that nothing was downloaded before; its extensions are fetched too.
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str("\n[cache]\nlocation = \"../cache\"\n");
    RealFileSystem.write(&toml, text.as_bytes()).unwrap();

    let (code, stdout, stderr) = mergus_with(&root, &["run"], env());
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    assert_eq!(published(&root).0.contract_version, 1);
    let (code, stdout, stderr) = mergus_with(&root, &["doctor"], env());
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    let pin = mergus_contracts::names::MENURA_VERSION;
    assert!(
        stdout.contains(&format!("menura/{pin}")) || stdout.contains(&format!("menura\\{pin}"))
    );
}
