//! MG-REQ-1035.5 and MG-REQ-1036.1: with the real binary on the demo project, whose source
//! allows `orders.amount` with the label `pii`, `mergus plan` refuses a malformed or unknown
//! model `pii` entry (`MG-1011`, `MG-1012`), and `mergus run` refuses the gold model that
//! publishes the column in stage 4 (`MG-1010`, exit code 1) until the model allows it. The
//! test skips when the DuckDB extensions are not cached and cannot be downloaded, and `CI` is
//! unset; in CI it fails instead.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{
    Database, DatabaseLocation, Environment, Extension, FileSystem, PortError, Process,
    ProcessCommand, Random,
};

/// Whether the DuckDB extensions a run loads are cached or can be downloaded. `false` skips
/// the test, unless `CI` is set: then it fails.
fn ready() -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!ci, "no user cache directory in CI");
        return false;
    };
    let database = RealDatabase::new(&cache_dir);
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    match session.load_extension(Extension::DuckLake) {
        Ok(()) => true,
        Err(PortError::ExtensionUnavailable { .. }) if !ci => false,
        Err(error) => panic!("the DuckDB extension `ducklake`: {error}"),
    }
}

/// Runs the real binary with `args` in `root`: its exit code, standard output and error.
fn mergus(root: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    (
        output.code,
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Appends `text` to the file `path`.
fn append(path: &Path, text: &str) {
    let mut contents = RealFileSystem.read(path).unwrap_or_default();
    contents.extend_from_slice(text.as_bytes());
    RealFileSystem.write(path, &contents).unwrap();
}

/// Writes the options of the gold model `orders` with `pii` as its `pii` option.
fn orders_pii(root: &Path, pii: &str) {
    let path = root
        .join("models")
        .join("gold")
        .join("sales")
        .join("mergus.toml");
    let text = format!("[orders]\npii = {pii}\n");
    RealFileSystem.write(&path, text.as_bytes()).unwrap();
}

/// A new demo project without a gold zone, whose source allows `orders.amount`.
fn demo() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!(
            "mergus-cli-pii-{:016x}",
            RealRandom::new().next_u64()
        ))
        .join("demo");
    RealFileSystem.create_dir_all(&root).unwrap();
    let (code, _, stderr) = mergus(&root, &["init", "--demo", "--yes"]);
    assert_eq!(code, Some(0), "{stderr}");
    // Without a gold zone, stage 6 is skipped: the run needs no Menura.
    let project = RealFileSystem.read(&root.join("project.toml")).unwrap();
    let project = String::from_utf8(project)
        .unwrap()
        .replace("[gold]\nprofile = \"local\"\nlocation = \"gold\"\n", "");
    RealFileSystem
        .write(&root.join("project.toml"), project.as_bytes())
        .unwrap();
    append(
        &root.join("sources").join("shop.toml"),
        "\n[pii]\n\"orders.amount\" = { allow = true, reason = \"a test of the gold gate\" }\n",
    );
    root
}

#[test]
fn mg_req_1036_1_run_refuses_gold_pii_in_stage4() {
    if !ready() {
        return;
    }
    let root = demo();
    let (code, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    assert!(stderr.contains("MG-1010"), "{stderr}");
    assert!(stderr.contains("model `orders`"), "{stderr}");
    assert!(
        stderr.contains("pii = { amount = { allow = true, reason = \"<why>\" } }"),
        "{stderr}"
    );

    orders_pii(&root, "{ amount = { allow = true, reason = \"\" } }");
    let (code, _, stderr) = mergus(&root, &["plan"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("MG-1011"), "{stderr}");

    orders_pii(&root, "{ amont = { none = true, reason = \"a typo\" } }");
    let (code, _, stderr) = mergus(&root, &["plan"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("MG-1012"), "{stderr}");
    assert!(stderr.contains("`amont`"), "{stderr}");

    orders_pii(
        &root,
        "{ amount = { allow = true, reason = \"revenue reports\" } }",
    );
    let (code, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
}
