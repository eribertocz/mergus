//! MG-REQ-0459: source files are never changed.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mergus_ports::{Database, SqlValue};
use serde_json::json;

use crate::world::{World, make_writable, source};

/// Every entry under `root`: its bytes for a file, its modification time and its mode.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, (Option<Vec<u8>>, SystemTime, u32)> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        let metadata = std::fs::symlink_metadata(&path).unwrap();
        let bytes = if metadata.is_dir() {
            pending.extend(
                std::fs::read_dir(&path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
            None
        } else {
            Some(std::fs::read(&path).unwrap())
        };
        entries.insert(
            path,
            (
                bytes,
                metadata.modified().unwrap(),
                metadata.permissions().mode(),
            ),
        );
    }
    entries
}

#[test]
fn mg_req_0459_source_files_untouched() {
    let mut world = World::new("untouched");
    let orders =
        source(json!({ "path": "**/*.csv", "format": "csv", "key": "id", "vanished": "delete" }));
    world.write("a.csv", b"id,amount\n1,10\n", 0);
    world.write("sub/b.csv", b"id,amount\n2,20\n", 0);
    world.write("bad.csv", b"id,amount\n3,30\n", 0);
    let location = world.location();
    for path in ["a.csv", "sub/b.csv", "bad.csv"] {
        std::fs::set_permissions(location.join(path), std::fs::Permissions::from_mode(0o444))
            .unwrap();
    }
    for directory in [location.join("sub"), location.clone()] {
        std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o555)).unwrap();
    }
    let before = snapshot(&location);
    world.load(&orders).unwrap();
    world.load(&orders).unwrap();
    assert_eq!(snapshot(&location), before);

    // The connection that reads the files cannot read outside the location, nor lift that.
    let mut connection = world.database.connect_files(&location).unwrap();
    let outside = world.root.join("outside.csv");
    std::fs::write(&outside, b"a\n1\n").unwrap();
    let outside = SqlValue::Text(outside.to_string_lossy().into_owned());
    assert!(
        connection
            .query_arrow("SELECT * FROM read_csv(?)", &[outside])
            .is_err()
    );
    assert!(
        connection
            .execute("SET enable_external_access = true", &[])
            .is_err()
    );
    assert_eq!(snapshot(&location), before);
    make_writable(&location);
}
