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

/// [`demo_with_gold`] without its gold zone, so that stage 6 is skipped and the run needs no
/// Menura.
fn demo() -> PathBuf {
    let root = demo_with_gold();
    let project = RealFileSystem.read(&root.join("project.toml")).unwrap();
    let project = String::from_utf8(project)
        .unwrap()
        .replace("[gold]\nprofile = \"local\"\nlocation = \"gold\"\n", "");
    RealFileSystem
        .write(&root.join("project.toml"), project.as_bytes())
        .unwrap();
    root
}

/// A new demo project whose source allows `orders.amount`.
fn demo_with_gold() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!(
            "mergus-cli-pii-{:016x}",
            RealRandom::new().next_u64()
        ))
        .join("demo");
    RealFileSystem.create_dir_all(&root).unwrap();
    let (code, _, stderr) = mergus(&root, &["init", "--demo", "--yes"]);
    assert_eq!(code, Some(0), "{stderr}");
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

/// The gold model `orders`, whose code is each one below, publishes the column `amount` of the
/// raw table under the name beside it. No run publishes it: the gate of stage 4, or the one of
/// stage 6 for a code that does not show what it reads, asks for its entry.
#[test]
fn mg_req_1036_1_a_gold_column_keeps_the_labels_of_what_it_reads() {
    if !ready() {
        return;
    }
    let root = demo_with_gold();
    let gold = root.join("models").join("gold").join("sales");
    for (code, published) in [
        (
            "SELECT * RENAME (amount AS total) FROM raw.shop__orders",
            "total",
        ),
        ("SELECT #3 AS id, id AS n FROM raw.shop__orders", "id"),
        (
            "SELECT CAST(o AS VARCHAR) AS whole FROM raw.shop__orders AS o",
            "whole",
        ),
        (
            "SELECT list(o.amount ORDER BY o.id) AS paid FROM raw.shop__orders AS o",
            "paid",
        ),
        (
            "SELECT id, amount AS paid FROM raw.shop__orders UNION BY NAME \
             SELECT NULL AS paid, id FROM raw.shop__orders",
            "paid",
        ),
        (
            "SELECT (SELECT max(amount)) AS most FROM raw.shop__orders GROUP BY id",
            "most",
        ),
    ] {
        RealFileSystem
            .write(&gold.join("orders.sql"), format!("{code}\n").as_bytes())
            .unwrap();
        RealFileSystem
            .write(&gold.join("mergus.toml"), b"[orders]\n")
            .unwrap();
        let (status, stdout, stderr) = mergus(&root, &["run"]);
        assert_eq!(status, Some(1), "{code}: {stdout}\n{stderr}");
        assert!(stderr.contains("MG-1010"), "{code}: {stderr}");
        let entry = format!("pii = {{ {published} = {{ allow = true, reason = \"<why>\" }} }}");
        assert!(stderr.contains(&entry), "{code}: {stderr}");
    }
}
