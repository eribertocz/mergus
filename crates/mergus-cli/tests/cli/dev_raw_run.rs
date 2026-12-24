//! MG-REQ-1205: `mergus run --env dev-ana`, the real binary on real DuckDB files, fills raw
//! and ops of its own, in the user cache directory, masked with `pii_key_dev`; the project's
//! `[raw]` and `[ops]` are not opened. The test skips when the DuckDB extensions the run loads
//! are not cached and cannot be downloaded and `CI` is unset; in CI it fails instead.

use std::path::{Path, PathBuf};

use mergus_contracts::hash::sha256_hex;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    Database, DatabaseLocation, Environment, FileSystem, Process, ProcessCommand, SqlText,
};
use mergus_security::{PII_KEY_DEV, SecretRef};

use crate::support::{has_extensions, new_project, write};

/// Runs the binary with `args` in `root`, the secret `pii_key_dev` set: its exit code, and its
/// standard output and error together.
#[cfg(test)]
fn mergus(root: &Path, args: &[&str]) -> (Option<i32>, String) {
    let key = SecretRef::from_name(PII_KEY_DEV).unwrap().variable();
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: vec![(key, "fedcba9876543210fedcba9876543210".to_owned())],
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.code, text)
}

/// Adds to the project at `root` the source `erp`, whose emails are decided `allow`, a model
/// that counts its masked emails, and the environment `dev-ana`. The credentials of the
/// project's `[raw]` cannot be resolved.
#[cfg(test)]
fn with_source(root: &Path) {
    let database = RealDatabase::new(&root.join("cache"));
    let location = DatabaseLocation::File(root.join("erp.duckdb"));
    let mut erp = database.connect(&location).unwrap();
    for sql in [
        "CREATE TABLE customers (id BIGINT, email VARCHAR)",
        "INSERT INTO customers VALUES (1, 'ana@example.com'), (2, 'bob@example.com'), (3, NULL)",
    ] {
        erp.execute(&SqlText::external(sql), &[]).unwrap();
    }
    write(
        &root.join("sources").join("erp.toml"),
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\n\
         [tables.customers]\nkey = \"id\"\n\n[pii]\n\
         \"customers.email\" = { allow = true, reason = \"needed\" }\n",
    );
    write(
        &root.join("models").join("masked.sql"),
        "SELECT id FROM raw.erp__customers WHERE length(email) = 64 AND email NOT LIKE '%@%'",
    );
    // Its result is kept in the same raw store (MG-REQ-0526).
    write(
        &root.join("models").join("mergus.toml"),
        "[masked]\nmaterialize = true\n",
    );
    write(
        &root.join("project.toml"),
        "name = \"sales\"\n\n[raw]\nprofile = \"local\"\nlocation = \"lake/raw\"\n\
         catalog = \"secret:raw_catalog\"\n\n[seeds.codes]\ncolumns = { id = \"BIGINT\" }\n\n\
         [environments.dev-ana]\n",
    );
}

/// The directory of raw and ops of `dev-ana` for the project at `root` (MG-REQ-1205.1).
#[cfg(test)]
pub fn own(root: &Path) -> PathBuf {
    let hash = sha256_hex(root.as_os_str().as_encoded_bytes());
    let dev = RealEnvironment.cache_dir().unwrap().join("mergus/dev");
    dev.join(&hash[..16]).join("dev-ana")
}

/// How many rows the step of `masked` wrote, from the events `text`.
#[cfg(test)]
fn masked_rows(text: &str) -> i64 {
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["type"] == "step_finished" && event["model"] == "masked")
        .and_then(|event| event["rows"].as_i64())
        .unwrap_or_else(|| panic!("no step of `masked`: {text}"))
}

#[test]
fn mg_req_1205_1_dev_raw_is_its_own_and_masked() {
    if !has_extensions() {
        return;
    }
    let root = new_project("dev-raw");
    with_source(&root);
    let run = ["run", "--env", "dev-ana", "--json"];
    let (code, text) = mergus(&root, &run);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(masked_rows(&text), 2);
    // A preview reads the raw of its environment as that run left it (MG-REQ-1308.1).
    let preview = ["preview", "masked", "--env", "dev-ana", "--json"];
    let (code, text) = mergus(&root, &preview);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("\"row_count\":2"), "{text}");
    let own = own(&root);
    let catalogs = ["raw", "ops"].map(|zone| own.join(zone).join("catalog.ducklake"));
    for catalog in &catalogs {
        assert!(
            RealFileSystem.exists(catalog).unwrap(),
            "{}",
            catalog.display()
        );
    }
    assert!(!RealFileSystem.exists(&root.join("lake")).unwrap());
    // Without one of the two, every table loads again from the start, and nothing kept in
    // raw is read.
    RealFileSystem.remove_dir_all(&own.join("ops")).unwrap();
    let (code, text) = mergus(&root, &run);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(masked_rows(&text), 2);
    for catalog in &catalogs {
        assert!(
            RealFileSystem.exists(catalog).unwrap(),
            "{}",
            catalog.display()
        );
    }
    // Only this project's directory, whose name is the hash of a root no other test has.
    RealFileSystem
        .remove_dir_all(own.parent().unwrap())
        .unwrap();
}
