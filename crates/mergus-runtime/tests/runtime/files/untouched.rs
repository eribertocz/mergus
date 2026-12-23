//! MG-REQ-0459: source files are never changed.

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{Database, Entry, EntryKind, FileSystem, SqlValue, sql};
use serde_json::json;

use crate::files::world::{World, source};

/// Every entry under `root`: what the port knows of it, and its bytes for a file.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, (Entry, Option<Vec<u8>>)> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        let entry = RealFileSystem.entry(&path).unwrap();
        let bytes = if entry.kind == EntryKind::Directory {
            pending.extend(RealFileSystem.list_dir(&path).unwrap());
            None
        } else {
            Some(RealFileSystem.read(&path).unwrap())
        };
        entries.insert(path, (entry, bytes));
    }
    entries
}

#[test]
fn mg_req_0459_source_files_untouched() {
    let mut world = World::new("untouched");
    let orders = source(json!({
        "path": "**/*.csv", "format": "csv", "key": "id", "vanished": "delete",
    }));
    world.write("a.csv", b"id,amount\n1,10\n");
    world.write("sub/b.csv", b"id,amount\n2,20\n");
    world.write("c.csv", b"id,amount\n3,30\n");
    let location = world.location();
    let before = snapshot(&location);
    world.load(&orders).unwrap();
    world.load(&orders).unwrap();
    assert_eq!(snapshot(&location), before);

    // The connection that reads the files cannot read outside the location, nor lift that.
    let mut connection = world.database.connect_files(&location).unwrap();
    let outside = world.root.join("outside.csv");
    RealFileSystem.write(&outside, b"a\n1\n").unwrap();
    let outside = SqlValue::Text(outside.to_string_lossy().into_owned());
    assert!(
        connection
            .query_arrow(&sql!("SELECT * FROM read_csv(?)"), &[outside])
            .is_err()
    );
    assert!(
        connection
            .execute(&sql!("SET enable_external_access = true"), &[])
            .is_err()
    );
    assert_eq!(snapshot(&location), before);
}
