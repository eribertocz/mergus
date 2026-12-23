//! MG-REQ-0515.2 through symbolic links: a raw catalog whose path reaches the project root
//! through a link is refused, on the real file system.

#![cfg(unix)]

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_adapter_ducklake::{Catalog, Clients, Profile, Zone, ZoneStorage};
use mergus_load::{RawError, open_raw, raw_catalog};
use mergus_ports::real::{RealFileSystem, RealRandom};
use mergus_ports::{Clock, FileSystem, Random, Timestamp};
use mergus_sim::{ClockFaults, DatabaseFaults, SimClock, SimDatabase};

#[cfg(test)]
fn sim_clock() -> Arc<dyn Clock> {
    Arc::new(SimClock::new(
        1,
        Timestamp::from_unix_nanos(0),
        ClockFaults::default(),
    ))
}

/// A `local` raw zone whose DuckDB catalog is `file`.
#[cfg(test)]
fn local(file: &Path) -> ZoneStorage {
    ZoneStorage {
        zone: Zone::Raw,
        profile: Profile::Local,
        location: "/srv/raw/data/".to_owned(),
        catalog: Catalog::DuckDb {
            file: file.display().to_string(),
        },
        data_path: "/srv/raw/data/".to_owned(),
        clients: Clients::OneProcess,
    }
}

/// A new, empty directory under the target directory of the tests.
#[cfg(test)]
fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-raw-link-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
/// Opens raw with its catalog at `file`, for the project at `root`, on the real files.
fn open(database: &SimDatabase, file: &Path, root: &Path) -> Result<(), RawError> {
    let files = RealFileSystem;
    open_raw(database, &files, &local(file), root, None, sim_clock()).map(drop)
}

#[cfg(test)]
/// Under `dir`: the project `project`, with `lake/raw.ducklake`; `into-project`, a link to
/// the project; `outside/raw.ducklake`, a link to the project's `lake/raw.ducklake`; and
/// `project-link`, another link to the project.
fn links(dir: &Path) -> PathBuf {
    let root = dir.join("project");
    RealFileSystem.create_dir_all(&root.join("lake")).unwrap();
    RealFileSystem.create_dir_all(&dir.join("outside")).unwrap();
    symlink(&root, dir.join("into-project")).unwrap();
    let inside = root.join("lake").join("raw.ducklake");
    RealFileSystem.write(&inside, b"").unwrap();
    symlink(&inside, dir.join("outside").join("raw.ducklake")).unwrap();
    symlink(&root, dir.join("project-link")).unwrap();
    root
}

#[test]
fn mg_req_0515_2_symlink_into_project_refused() {
    let dir = scratch();
    let root = links(&dir);
    let through = dir.join("into-project");
    let refused = [
        // A directory outside the project that is a link to the project.
        (root.clone(), through.join("catalog.ducklake")),
        (root.clone(), through.join("new").join("catalog.ducklake")),
        // A catalog file outside the project that is a link to one inside.
        (root.clone(), dir.join("outside").join("raw.ducklake")),
        // The project root itself reached through a link.
        (dir.join("project-link"), root.join("catalog.ducklake")),
    ];
    for (project, file) in refused {
        let database = SimDatabase::new(1, DatabaseFaults::default());
        let error = open(&database, &file, &project).err().unwrap();
        assert_eq!(error.code(), Some("MG-0502"), "{}", file.display());
        let RawError::CatalogInsideProject { path, .. } = &error else {
            panic!("{error}");
        };
        assert_eq!(path, &file.display().to_string());
        assert!(database.attached_encrypted().is_empty());
    }

    // A catalog genuinely outside the project is still attached.
    let database = SimDatabase::new(1, DatabaseFaults::default());
    open(
        &database,
        &dir.join("outside").join("catalog.ducklake"),
        &root,
    )
    .unwrap();
    assert_eq!(database.attached_encrypted().len(), 1);
    let _ = RealFileSystem.remove_dir_all(&dir);
}

#[test]
fn mg_req_0515_2_raw_catalog_resolves_links() {
    let dir = scratch();
    let root = links(&dir);
    let file = dir.join("into-project").join("catalog.ducklake");
    let error = raw_catalog(&RealFileSystem, &local(&file), &root, None)
        .err()
        .unwrap();
    assert_eq!(error.code(), Some("MG-0502"));
    let outside = dir.join("outside").join("catalog.ducklake");
    let catalog = raw_catalog(&RealFileSystem, &local(&outside), &root, None).unwrap();
    assert_eq!(catalog.metadata, outside.display().to_string());
    let _ = RealFileSystem.remove_dir_all(&dir);
}
