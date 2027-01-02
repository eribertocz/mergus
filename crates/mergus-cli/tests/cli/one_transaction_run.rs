//! MG-REQ-0906 with the real binary: what a command that stopped between the commit of a
//! publication and its pointer left is ended by the next one that writes. The store is in a file
//! here, and in PostgreSQL in the tests with containers.

#![cfg(test)]

use std::path::Path;

use mergus_ports::FileSystem as _;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use crate::containers::store::{done, ids, project};
use crate::support::{has_extensions, published_in, write};

/// The last event of `mergus <args> --json` in `root`, whose secret `lake` is `lake`.
fn last(root: &Path, lake: &str, args: &[&str]) -> Value {
    let printed = done(root, lake, &[args, &["--json"]].concat());
    serde_json::from_str(printed.lines().last().unwrap()).unwrap()
}

/// How many versions of the store `lake` of `root` are publications.
fn publications(root: &Path, lake: &str) -> usize {
    let versions = last(root, lake, &["versions", "gold.sales.codes"]);
    versions["result"]["versions"].as_array().unwrap().len()
}

/// Publishes twice in `root`, puts the pointer back where it was before the second commit, and
/// checks what the next commands see and do.
pub(crate) fn a_stop_before_the_pointer(root: &Path, lake: &str) {
    let pointer = published_in(root).join("catalog/envs/prod/latest");
    let named = || {
        let latest: Value =
            serde_json::from_slice(&RealFileSystem.read(&pointer).unwrap()).unwrap();
        latest["manifest_id"].as_str().unwrap().to_owned()
    };
    done(root, lake, &["run"]);
    let (before, kept) = (named(), RealFileSystem.read(&pointer).unwrap());
    write(&root.join("code/seeds/codes.csv"), "id\n7\n8\n9\n");
    done(root, lake, &["run"]);
    let after = named();
    assert_ne!(before, after);
    assert_eq!(publications(root, lake), 2);
    RealFileSystem.write(&pointer, &kept).unwrap();

    // A command that only reads leaves it, and tells the publication before.
    let status = done(root, lake, &["status", "--json"]);
    assert!(status.contains(&before), "{status}");
    assert_eq!(named(), before);
    // The next one that writes ends it, computes nothing and commits nothing in gold.
    let ran = done(root, lake, &["run", "--json"]);
    assert!(!ran.contains("step_started"), "{ran}");
    assert_eq!(named(), after);
    assert_eq!(ids(root, lake), ["7", "8", "9"]);
    assert_eq!(publications(root, lake), 2);
    done(root, lake, &["run"]);
    assert_eq!(named(), after);
}

#[test]
fn mg_req_0906_4_the_next_run_ends_a_publication_in_a_file() {
    if !has_extensions() {
        return;
    }
    a_stop_before_the_pointer(&project("one-transaction"), "");
}
