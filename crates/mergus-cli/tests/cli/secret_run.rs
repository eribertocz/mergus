//! MG-REQ-0145, INV-06: no secret value appears in any output. With the real binary on the
//! demo project, whose source gains a column of emails decided `pseudonymize`, so the run
//! reads the secret `pii_key`: `mergus run` in each output mode, `mergus doctor`, and a run
//! whose key is too short, which fails. Neither value appears on standard output or error,
//! nor in any file the runs leave: raw, ops, the load registry and the project. The test
//! skips when the DuckDB extensions are not cached and cannot be downloaded, and `CI` is
//! unset; in CI it fails instead.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{
    Database, DatabaseLocation, EntryKind, Environment, Extension, FileSystem, PortError, Process,
    ProcessCommand, Random, SqlText,
};
use mergus_security::{PII_KEY, SecretRef};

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

/// Runs the real binary with `args` in `root`, the secret `pii_key` set to `key`: its exit
/// code, and its standard output and error together.
fn mergus(root: &Path, args: &[&str], key: &str) -> (Option<i32>, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: vec![(key_variable(), key.to_owned())],
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.code, text)
}

/// The environment variable of the secret `pii_key`.
fn key_variable() -> String {
    SecretRef::from_name(PII_KEY).unwrap().variable()
}

/// Every file under `dir`, recursively.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in RealFileSystem.list_dir(dir).unwrap() {
        match RealFileSystem.entry(&path).unwrap().kind {
            EntryKind::Directory => files.extend(files_under(&path)),
            EntryKind::File => files.push(path),
            EntryKind::SymbolicLink | EntryKind::Other => {}
        }
    }
    files
}

/// A distinct secret value of `len` bytes.
fn secret(prefix: &str, len: usize) -> String {
    let value = format!("{prefix}{:032x}", RealRandom::new().next_u64());
    value[..len].to_owned()
}

/// The demo project in a new directory, without its gold zone, so stage 6 needs no Menura,
/// and whose source gains `contact`, a column of emails decided `pseudonymize`.
fn demo() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-cli-secret-{:016x}",
        RealRandom::new().next_u64()
    ));
    let root = dir.join("demo");
    RealFileSystem.create_dir_all(&root).unwrap();
    let (code, text) = mergus(&root, &["init", "--demo", "--yes"], "");
    assert_eq!(code, Some(0), "{text}");
    let project = String::from_utf8(RealFileSystem.read(&root.join("project.toml")).unwrap())
        .unwrap()
        .replace("[gold]\nprofile = \"local\"\nlocation = \"gold\"\n", "");
    RealFileSystem
        .write(&root.join("project.toml"), project.as_bytes())
        .unwrap();
    let source = root.join("sources").join("shop.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&source).unwrap()).unwrap();
    text.push_str("\n[pii]\n\"orders.contact\" = \"pseudonymize\"\n");
    RealFileSystem.write(&source, text.as_bytes()).unwrap();
    let data = root.join("data").join("shop.duckdb");
    let database = RealDatabase::new(&root.join("cache"));
    let mut shop = database.connect(&DatabaseLocation::File(data)).unwrap();
    for sql in [
        "ALTER TABLE orders ADD COLUMN contact VARCHAR",
        "UPDATE orders SET contact = 'buyer' || id || '@example.com'",
    ] {
        shop.execute(&SqlText::external(sql), &[]).unwrap();
    }
    root
}

#[test]
fn mg_req_0145_no_secret_in_any_output() {
    if !ready() {
        return;
    }
    let root = demo();
    let key = secret("inv06-pii-key-", 40);
    let short = secret("inv06-short-", 20);
    let mut outputs = Vec::new();
    for args in [
        &["run"][..],
        &["run", "--json"],
        &["run", "--verbose"],
        &["doctor"],
    ] {
        let (code, text) = mergus(&root, args, &key);
        if args[0] == "run" {
            assert_eq!(code, Some(0), "{args:?}: {text}");
        }
        outputs.push((format!("{args:?}"), text));
    }
    // A key shorter than 32 bytes fails the run: the error names the secret, not its value.
    for args in [&["run"][..], &["run", "--json"]] {
        let (code, text) = mergus(&root, args, &short);
        assert_eq!(code, Some(1), "{args:?}: {text}");
        assert!(text.contains("MG-1003"), "{args:?}: {text}");
        outputs.push((format!("{args:?} with a short key"), text));
    }
    let dir = root.parent().unwrap();
    for path in files_under(dir) {
        let bytes = RealFileSystem.read(&path).unwrap();
        outputs.push((
            path.display().to_string(),
            String::from_utf8_lossy(&bytes).into_owned(),
        ));
    }
    for (output, text) in &outputs {
        for value in [&key, &short] {
            assert!(
                !text.contains(value.as_str()),
                "{output} holds a secret value"
            );
        }
    }
}
