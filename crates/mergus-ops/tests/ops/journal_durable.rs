//! A journal survives a crash in the middle of a line, and is flushed to the disk at the
//! boundaries of the run's stages (MG-REQ-1102).

#[cfg(test)]
use crate::common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use common::{FILES, NOW, RUN, database, event, reopen, settings, started, step};
use common::{strings, temp_root};
use mergus_ops::{Journal, JournalLines, LineKind, OpsError, recover};
use mergus_ports::{FileSystem, PortError, SeekRead, Timestamp, sql};
use serde_json::json;

const OTHER: &str = "0af7651916cd43dd8448eb211c80319c";
const AT: &str = "2026-11-22T23:15:14.000Z";

#[test]
fn mg_req_1102_torn_last_line_loads() {
    let root = temp_root("torn");
    let settings = settings(&root);
    let mut journal = Journal::create(&FILES, &settings, OTHER, None).unwrap();
    journal
        .append(LineKind::Event, &started(OTHER, AT))
        .unwrap();
    journal
        .append(LineKind::Step, &step(OTHER, "orders", 3, AT))
        .unwrap();
    let path = journal.close();
    // The process is killed in the middle of its third line.
    let mut bytes = FILES.read(&path).unwrap();
    bytes.extend_from_slice(br#"{"kind":"step","data":{"run_id":"0af76"#);
    FILES.write(&path, &bytes).unwrap();

    let now = Timestamp::from_unix_nanos(NOW);
    let recovery = recover(&database(&root), &FILES, &settings, RUN, now).unwrap();
    assert_eq!(recovery.loaded, std::slice::from_ref(&path));
    assert!(recovery.kept.is_empty());
    let mut store = reopen(&root);
    let runs = strings(
        &mut store,
        &sql!("SELECT run_id || ' ' || status FROM runs"),
    );
    assert_eq!(runs, [format!("{OTHER} crashed")]);
    let steps = strings(
        &mut store,
        &sql!("SELECT model || ' ' || \"rows\" FROM steps"),
    );
    assert_eq!(steps, ["orders 3"]);
}

#[test]
fn mg_req_1102_torn_line_only_at_the_end() {
    let first = json!({"kind": "event", "data": started(OTHER, AT)}).to_string();
    let torn = r#"{"kind":"step","da"#;
    // A bad line followed by others is not a torn last line: the journal is rejected.
    let text = format!("{first}\n{torn}\n{first}\n");
    let error = JournalLines::parse("j", &text).unwrap_err();
    assert!(matches!(error, OpsError::Journal { line: 2, .. }));
    // A last line ended by a newline was written whole: it is not torn.
    let text = format!("{first}\n{torn}\n");
    let error = JournalLines::parse("j", &text).unwrap_err();
    assert!(matches!(error, OpsError::Journal { line: 2, .. }));
    // An unended last line that is a whole object is read.
    let text = format!("{first}\n{first}");
    assert_eq!(JournalLines::parse("j", &text).unwrap().lines.len(), 2);
    // An unended last line that is not JSON is ignored.
    let text = format!("{first}\n{torn}");
    assert_eq!(JournalLines::parse("j", &text).unwrap().lines.len(), 1);
}

#[cfg(test)]
/// The real file system, recording the files it flushes to the disk.
#[derive(Default)]
struct Recording {
    synced: Mutex<Vec<PathBuf>>,
}

#[cfg(test)]
impl FileSystem for Recording {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        FILES.read(path)
    }
    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        FILES.open(path)
    }
    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        FILES.create(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        FILES.write(path, contents)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        FILES.remove_file(path)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        FILES.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        FILES.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        FILES.exists(path)
    }
    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        self.synced.lock().unwrap().push(path.to_owned());
        FILES.sync_file(path)
    }
}

#[test]
fn mg_req_1102_journal_synced_at_stage_boundaries() {
    let root = temp_root("synced");
    let settings = settings(&root);
    let files = Recording::default();
    let mut journal = Journal::create(&files, &settings, OTHER, None).unwrap();
    let count = || files.synced.lock().unwrap().len();
    let boundaries = [
        ("run_started", true),
        ("plan_ready", true),
        ("step_started", false),
        ("diagnostic", false),
        ("quality_result", false),
        ("step_finished", true),
        ("published", true),
        ("run_finished", true),
    ];
    let mut expected = 0;
    for (sequence, (kind, boundary)) in (1..).zip(boundaries) {
        let data = event(OTHER, kind, sequence, AT, json!({}));
        journal.append(LineKind::Event, &data).unwrap();
        expected += usize::from(boundary);
        assert_eq!(count(), expected, "after `{kind}`");
    }
    journal
        .append(LineKind::Step, &step(OTHER, "orders", 3, AT))
        .unwrap();
    assert_eq!(count(), expected);
    let path = journal.close();
    assert!(files.synced.lock().unwrap().iter().all(|p| *p == path));
}
