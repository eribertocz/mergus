//! Tests of loads of file tables, read by the real DuckDB from a folder on disk and written
//! through storage adapters in memory (MG-REQ-0453, MG-REQ-0454, MG-REQ-0456 to
//! MG-REQ-0459), and the raw names of their columns (MG-REQ-0455).

use crate::raw::memory;

mod column_names;
mod formats;
mod held;
mod names;
mod pii;
mod registry;
mod resume;
mod rows;
mod trigger;
mod types;
mod untouched;
pub(crate) mod world;

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use mergus_load::{FileLoadError, LOADS, LoadMode};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{Entry, FileSystem, Message, PortError, SeekRead};
use serde_json::json;

use world::{World, column, sorted, source, statuses};

#[cfg(test)]
/// A file system that reads the real one, and changes `path` under the reader's feet: the
/// second time it is described, it has another size and other bytes.
struct Shifting {
    path: PathBuf,
    seen: Mutex<usize>,
}

#[cfg(test)]
impl FileSystem for Shifting {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        RealFileSystem.read(path)
    }
    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let mut bytes = Vec::new();
        RealFileSystem.open(path)?.read_to_end(&mut bytes).unwrap();
        if path == self.path && *self.seen.lock().unwrap() > 1 {
            bytes.push(b'\n');
        }
        Ok(Box::new(Cursor::new(bytes)))
    }
    fn write(&self, _: &Path, _: &[u8]) -> Result<(), PortError> {
        Err(PortError::Failed(Message::said(
            "a load never writes a file",
        )))
    }
    fn remove_file(&self, _: &Path) -> Result<(), PortError> {
        Err(PortError::Failed(Message::said(
            "a load never removes a file",
        )))
    }
    fn create_dir_all(&self, _: &Path) -> Result<(), PortError> {
        Err(PortError::Failed(Message::said(
            "a load never creates a directory",
        )))
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        RealFileSystem.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        RealFileSystem.exists(path)
    }
    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        let mut entry = RealFileSystem.entry(path)?;
        if path == self.path {
            let mut seen = self.seen.lock().unwrap();
            *seen += 1;
            if *seen > 1 {
                entry.size += 1;
            }
        }
        Ok(entry)
    }
}

#[test]
fn mg_req_0453_content_decides_what_is_read() {
    let mut world = World::new("content");
    let orders = source(json!({ "path": "**/*.csv", "format": "csv" }));
    world.write("a.csv", b"id,amount\n1,10\n2,20\n");
    world.write("b.csv", b"id,amount\n3,30\n");
    let first = world.load(&orders).unwrap();
    assert_eq!(first.mode, LoadMode::Full);
    assert_eq!(first.rows, 3);
    assert_eq!(
        statuses(&world, &first.load_id),
        ["a.csv read 2", "b.csv read 1"]
    );

    unchanged_and_touched(&mut world, &orders);
    duplicates_and_moves(&mut world, &orders);
    resume_skips_committed_files(&mut world, &orders);
    changed_while_read(&mut world, &orders);
}

#[cfg(test)]
/// MG-REQ-0453.1 and .2: an unchanged file is not opened; a touched one is not read.
fn unchanged_and_touched(world: &mut World, orders: &mergus_project::Source) {
    // MG-REQ-0453.1: same path, size and time: not opened, no row; the mode is incremental.
    let second = world.load(orders).unwrap();
    assert_eq!((second.mode, second.rows), (LoadMode::Incremental, 0));
    assert!(second.files.is_empty());
    assert_eq!(
        column(&world.loads(), "mode"),
        [Some("full".into()), Some("incremental".into())]
    );

    // MG-REQ-0453.2: only touched: not read, the new time recorded.
    world.touch("a.csv");
    let touched = world.load(orders).unwrap();
    assert_eq!(statuses(world, &touched.load_id), ["a.csv touched 0"]);
    assert_eq!(touched.files[0].modified_at, world.modified("a.csv"));
}

#[cfg(test)]
/// MG-REQ-0453.3: copies and moved files are duplicates.
fn duplicates_and_moves(world: &mut World, orders: &mergus_project::Source) {
    // MG-REQ-0453.3: a copy of a current file is a duplicate, named with its original.
    world.write("c.csv", b"id,amount\n3,30\n");
    let copied = world.load(orders).unwrap();
    assert_eq!(statuses(world, &copied.load_id), ["c.csv duplicate 0"]);
    assert_eq!(
        copied.duplicates,
        [("c.csv".to_owned(), "b.csv".to_owned())]
    );
    assert_eq!(copied.files[0].duplicate_of.as_deref(), Some("b.csv"));

    // A file moved under `vanished = "keep"`: the old path vanished first, so the new one is
    // a duplicate of it, and nothing is reloaded.
    RealFileSystem
        .create_dir_all(&world.location().join("moved"))
        .unwrap();
    RealFileSystem
        .rename(
            &world.location().join("a.csv"),
            &world.location().join("moved/a.csv"),
        )
        .unwrap();
    let moved = world.load(orders).unwrap();
    assert_eq!(moved.rows, 0);
    assert_eq!(
        statuses(world, &moved.load_id),
        ["a.csv vanished 0", "moved/a.csv duplicate 0"]
    );
    assert_eq!(
        world
            .store
            .at("raw.exports__orders", world.store.commits())
            .num_rows(),
        3
    );
}

#[cfg(test)]
/// MG-REQ-0453.4: each file read is one commit; an interrupted load resumes with its load id
/// and does not read again the files it committed.
fn resume_skips_committed_files(world: &mut World, orders: &mergus_project::Source) {
    world.write("d.csv", b"id,amount\n4,40\n");
    world.write("e.csv", b"id,amount\n5,50\n");
    let commits = world.store.commits();
    assert!(world.load_with(&RealFileSystem, orders, Some(1)).is_err());
    assert_eq!(world.store.commits(), commits + 1);
    // `d.csv` changed after its rows were committed: it is read again, its old rows dropped.
    world.write("d.csv", b"id,amount\n4,41\n");
    let resumed = world.load(orders).unwrap();
    assert!(resumed.resumed);
    assert_eq!(
        statuses(world, &resumed.load_id),
        ["d.csv read 1", "e.csv read 1"]
    );
    let files = column(&world.changes(), "_source_file");
    assert_eq!(
        files
            .iter()
            .filter(|file| file.as_deref() == Some("d.csv"))
            .count(),
        1
    );
    assert_eq!(world.current().num_rows(), 5);
    assert!(sorted(&world.current(), "amount").contains(&"41".to_owned()));
    assert!(!sorted(&world.changes(), "amount").contains(&"40".to_owned()));
}

#[cfg(test)]
/// MG-REQ-0453.5: a file that changes while it is read fails the table, retryable, with
/// nothing of it kept; the next run reads it again.
fn changed_while_read(world: &mut World, orders: &mergus_project::Source) {
    world.write("f.csv", b"id,amount\n6,60\n");
    let shifting = Shifting {
        path: world.location().join("f.csv"),
        seen: Mutex::new(0),
    };
    let error = world.load_with(&shifting, orders, None).unwrap_err();
    assert!(matches!(&error, FileLoadError::Changed { file, .. } if file == "f.csv"));
    assert_eq!(error.code(), Some("MG-0416"));
    assert!(!column(&world.changes(), "_source_file").contains(&Some("f.csv".into())));
    let again = world.load(orders).unwrap();
    assert_eq!(statuses(world, &again.load_id), ["f.csv read 1"]);
}

/// A crash between the commit of the last file and the last commit of the load: the next load
/// reads no file again, and its rows reach the current table.
#[test]
fn mg_req_1355_a_crash_before_the_last_commit_loses_no_row() {
    let mut world = World::new("last-commit");
    // Later than the files are written: a file the cut load committed was not modified since.
    world.clock.advance(Duration::from_secs(20 * 365 * 86_400));
    let orders = source(json!({ "path": "**/*.csv", "format": "csv" }));
    world.write("a.csv", b"id,amount\n1,10\n");
    world.load(&orders).unwrap();
    world.write("b.csv", b"id,amount\n2,20\n");
    let commits = world.store.commits();
    assert!(world.load_with(&RealFileSystem, &orders, Some(1)).is_err());
    assert_eq!(world.store.commits(), commits + 1);
    assert_eq!(sorted(&world.current(), "id"), ["1"]);

    let resumed = world.load(&orders).unwrap();
    assert!(resumed.resumed);
    assert_eq!(sorted(&world.current(), "id"), ["1", "2"]);
    assert_eq!(sorted(&world.changes(), "id"), ["1", "2"]);
    // The next load finds nothing to do, and commits its mark only.
    let writes = world.store.writes.len();
    world.load(&orders).unwrap();
    assert_eq!(world.store.writes[writes..].len(), 1);
    assert_eq!(world.store.writes[writes].0, LOADS);
}

/// MG-REQ-0514.1 and MG-REQ-0453.4: a load that failed after a file was committed is not recorded,
/// and neither is one that a person cancelled: the next one goes on with it.
#[test]
fn mg_req_0514_1_a_load_to_go_on_with_is_not_recorded_as_failed() {
    let mut world = World::new("unrecorded");
    world.clock.advance(Duration::from_secs(20 * 365 * 86_400));
    let orders = source(json!({ "path": "*.csv", "format": "csv" }));
    world.write("a.csv", b"id,amount\n1,10\n");
    world.load(&orders).unwrap();
    let recorded = world.loads().num_rows();
    world.write("b.csv", b"id,amount\n2,20\n");
    world.is_cancelled = true;
    let error = world.load(&orders).unwrap_err();
    assert!(matches!(error, FileLoadError::Cancelled), "{error}");
    world.is_cancelled = false;
    assert_eq!(world.loads().num_rows(), recorded);

    world.write("f.csv", b"id,amount\n6,60\n");
    let shifting = Shifting {
        path: world.location().join("f.csv"),
        seen: Mutex::new(0),
    };
    let error = world.load_with(&shifting, &orders, None).unwrap_err();
    assert!(matches!(error, FileLoadError::Changed { .. }), "{error}");
    assert_eq!(sorted(&world.changes(), "id"), ["1", "2"]);
    assert_eq!(world.loads().num_rows(), recorded);
    assert!(world.load(&orders).unwrap().resumed);
    assert_eq!(sorted(&world.current(), "id"), ["1", "2", "6"]);
}
