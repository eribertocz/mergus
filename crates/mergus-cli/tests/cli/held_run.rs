//! MG-REQ-0406.2: `mergus run` reports each column the PII detector held as an `MG-1008`
//! warning, which does not change its exit code. With the real binary on the demo project,
//! whose source gains a column of emails. The test skips when the DuckDB extensions are not
//! cached and cannot be downloaded, and `CI` is unset; in CI it fails instead.

#![cfg(test)]

use crate::new_rows_run::can_publish;
use std::path::Path;

use mergus_ports::real::{RealDatabase, RealFileSystem, RealProcess};
use mergus_ports::{Database, DatabaseLocation, FileSystem, Process, ProcessCommand, SqlText};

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

#[test]
fn mg_req_0406_run_reports_held_columns() {
    if !can_publish() {
        return;
    }
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-cli-held").join("demo");
    RealFileSystem.create_dir_all(&root).unwrap();
    let (code, _, stderr) = mergus(&root, &["init", "--demo", "--yes"]);
    assert_eq!(code, Some(0), "{stderr}");
    let data = root.join("files").join("shop.duckdb");
    let database = RealDatabase::new(&root.join("cache"));
    let mut shop = database.connect(&DatabaseLocation::File(data)).unwrap();
    for sql in [
        "ALTER TABLE orders ADD COLUMN contact VARCHAR",
        "UPDATE orders SET contact = 'buyer' || id || '@example.com'",
    ] {
        shop.execute(&SqlText::external(sql), &[]).unwrap();
    }
    drop(shop);
    let (code, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    let warning = "table shop.orders: column contact looks personal (email) and was not \
                   loaded; add one of these lines under [pii] in code/sources/shop.toml:";
    assert!(stderr.contains("MG-1008"), "{stderr}");
    assert!(stderr.contains(warning), "{stderr}");
    assert!(
        stderr.contains("\"orders.contact\" = { none = true, reason = \"<why>\" }"),
        "{stderr}"
    );
}
