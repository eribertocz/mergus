//! MG-REQ-1355.3: an entry of the audit log reads and writes a bounded part of it, and the
//! chain still verifies.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mergus_ops::{OpsSettings, append_audit};
use mergus_ports::real::{RealClock, RealFileSystem, RealRandom};
use mergus_ports::{FileLock, FileSystem, PortError, Random, SeekRead};
use mergus_security::{next_link, verify_audit};
use mergus_sim::SimFileSystem;

use crate::audit::{clock, entry};

/// A file system that counts the bytes read and written, and the files opened.
#[derive(Default)]
struct Counted {
    inner: SimFileSystem,
    read: Arc<AtomicUsize>,
    written: AtomicUsize,
}

/// A stream whose reads are counted.
struct Stream(Box<dyn SeekRead>, Arc<AtomicUsize>);

#[cfg(test)]
impl Read for Stream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read(bytes)?;
        self.1.fetch_add(read, Ordering::Relaxed);
        Ok(read)
    }
}

#[cfg(test)]
impl Seek for Stream {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

#[cfg(test)]
impl FileSystem for Counted {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        let bytes = self.inner.read(path)?;
        self.read.fetch_add(bytes.len(), Ordering::Relaxed);
        Ok(bytes)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let stream = self.inner.open(path)?;
        Ok(Box::new(Stream(stream, Arc::clone(&self.read))))
    }

    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        self.written.fetch_add(contents.len(), Ordering::Relaxed);
        self.inner.append(path, length, contents)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.written.fetch_add(contents.len(), Ordering::Relaxed);
        self.inner.write(path, contents)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.inner.rename(from, to)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

/// A log of `entries` chained entries, none of them read back.
#[cfg(test)]
fn log(entries: usize) -> String {
    let mut log = String::new();
    let mut last = String::new();
    for sequence in 1..=entries {
        let (_, previous) = next_link(&last);
        last = format!(
            "{{\"action\":\"run\",\"environment\":\"prod\",\"exit_code\":0,\
             \"previous\":\"{previous}\",\"run_id\":\"4bf92f3577b34da6a3ce929d0e0e4736\",\
             \"sequence\":{sequence},\"time\":\"2026-11-22T23:15:14.000Z\"}}"
        );
        log.push_str(&last);
        log.push('\n');
    }
    log
}

#[test]
fn mg_req_1355_work_grows_with_the_change_in_the_audit_log() {
    let settings = OpsSettings::of_project(Path::new("/project"), None);
    let work = |entries: usize| {
        let files = Counted::default();
        files.inner.create_dir_all(&settings.dir).unwrap();
        let log = log(entries);
        files
            .inner
            .write(&settings.audit(), log.as_bytes())
            .unwrap();
        append_audit(&files, &settings, &entry("run", None, None), None, &clock()).unwrap();
        let text = String::from_utf8(files.inner.read(&settings.audit()).unwrap()).unwrap();
        assert!(text.starts_with(&log));
        let check = verify_audit(&text);
        assert_eq!((check.entries, check.findings), (entries + 1, Vec::new()));
        let read = files.read.load(Ordering::Relaxed);
        (read, files.written.load(Ordering::Relaxed))
    };
    let (small, large) = (work(10), work(10_000));
    assert_eq!(small.0, large.0);
    // `sequence` alone has more digits.
    assert_eq!(small.1 + "10001".len() - "11".len(), large.1);
}

/// What a write that was cut left of its line, at any byte, is no entry: the next one takes
/// its place. A whole line keeps its place, with or without its line feed.
#[test]
fn mg_req_1355_a_cut_line_is_replaced_by_the_next_entry() {
    let settings = OpsSettings::of_project(Path::new("/project"), None);
    for entries in [1, 2, 9] {
        let whole = log(entries);
        let before = log(entries - 1);
        for cut in before.len()..=whole.len() {
            let files = SimFileSystem::new();
            files.create_dir_all(&settings.dir).unwrap();
            files
                .write(&settings.audit(), &whole.as_bytes()[..cut])
                .unwrap();
            append_audit(&files, &settings, &entry("run", None, None), None, &clock()).unwrap();
            let text = String::from_utf8(files.read(&settings.audit()).unwrap()).unwrap();
            let kept = if cut + 1 >= whole.len() {
                &whole
            } else {
                &before
            };
            assert!(text.starts_with(kept), "cut at {cut}: {text}");
            let check = verify_audit(&text);
            let expected = kept.lines().count() + 1;
            assert_eq!(
                (check.entries, check.findings),
                (expected, Vec::new()),
                "cut at {cut}"
            );
        }
    }
}

/// Lines that are no entries, which only a hand can leave, are kept and still counted.
#[test]
fn mg_req_1355_lines_that_are_no_entries_are_counted() {
    let settings = OpsSettings::of_project(Path::new("/project"), None);
    for (before, foreign) in [(0, 1), (3, 1), (3, 60), (60, 3)] {
        let files = SimFileSystem::new();
        files.create_dir_all(&settings.dir).unwrap();
        let text = log(before) + &"an edited line that is not JSON\n".repeat(foreign);
        files.write(&settings.audit(), text.as_bytes()).unwrap();
        append_audit(&files, &settings, &entry("run", None, None), None, &clock()).unwrap();
        let after = String::from_utf8(files.read(&settings.audit()).unwrap()).unwrap();
        let check = verify_audit(&after);
        assert!(after.starts_with(&text));
        assert_eq!(check.entries, before + foreign + 1);
        // Only the foreign lines are found: the new one follows them.
        let lines: Vec<usize> = check.findings.iter().map(|finding| finding.line).collect();
        let expected: Vec<usize> = (before + 1..=before + foreign).collect();
        assert_eq!(lines, expected);
    }
}

/// Writers at once wait for each other: every entry is in the log, in one chain.
#[test]
fn mg_req_1355_two_writers_at_once_keep_one_chain() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-audit-writers-{:016x}",
        RealRandom::new().next_u64()
    ));
    let settings = OpsSettings::of_project(&dir, None);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                for _ in 0..25 {
                    let entry = entry("run", None, None);
                    append_audit(&RealFileSystem, &settings, &entry, None, &RealClock::new())
                        .unwrap();
                }
            });
        }
    });
    let text = String::from_utf8(RealFileSystem.read(&settings.audit()).unwrap()).unwrap();
    let check = verify_audit(&text);
    assert_eq!((check.entries, check.findings), (50, Vec::new()));
    RealFileSystem.remove_dir_all(&dir).unwrap();
}
