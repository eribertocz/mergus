//! MG-REQ-1355.1: a file is read once and a text parsed once, until the file changes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use mergus_ports::real::{RealClock, RealFileSystem};
use mergus_ports::{
    Clock, Disk, FileSystem, Message, ParseOnce, PortError, ReadOnce, SeekRead, SqlParser,
};
#[cfg(unix)]
use mergus_ports::{Process, ProcessCommand, real::RealProcess};

/// The real file system, which records the files read.
#[derive(Default)]
struct Recorded(Mutex<Vec<String>>);

#[cfg(test)]
impl Recorded {
    /// The names of the files read since the last call.
    fn taken(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }

    fn record(&self, path: &Path) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        self.0.lock().unwrap().push(name);
    }
}

#[cfg(test)]
impl FileSystem for Recorded {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.record(path);
        RealFileSystem.read(path)
    }
    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.record(path);
        RealFileSystem.open(path)
    }
    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        RealFileSystem.create(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        RealFileSystem.write(path, contents)
    }
    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        RealFileSystem.append(path, length, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        RealFileSystem.write_new(path, contents)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.remove_file(path)
    }
    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.remove_dir_all(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        RealFileSystem.rename(from, to)
    }
    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        RealFileSystem.rename_dir(from, to)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        RealFileSystem.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        RealFileSystem.exists(path)
    }
    fn disk(&self, _: &Path) -> Disk {
        Disk {
            network: Some("nfs4".to_owned()),
            encrypted: Some(true),
            ..Disk::default()
        }
    }
}

/// Whether `path` is a `.sql` file.
#[cfg(test)]
fn is_sql(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "sql")
}

/// An empty directory of this test binary.
#[cfg(test)]
fn empty(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if RealFileSystem.exists(&dir).unwrap() {
        RealFileSystem.remove_dir_all(&dir).unwrap();
    }
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

/// Everything `files.open(path)` gives.
#[cfg(test)]
fn opened(files: &dyn FileSystem, path: &Path) -> Vec<u8> {
    let mut contents = Vec::new();
    let mut open = files.open(path).unwrap();
    open.read_to_end(&mut contents).unwrap();
    contents
}

#[test]
fn mg_req_1355_a_file_is_read_once() {
    let dir = empty("once-read");
    let (model, state) = (dir.join("a.sql"), dir.join("a.json"));
    let recorded = Recorded::default();
    let files = ReadOnce::new(&recorded, is_sql);
    // A file that is missing is looked for again.
    assert!(matches!(files.read(&model), Err(PortError::NotFound(_))));
    RealFileSystem.write(&model, b"one").unwrap();
    RealFileSystem.write(&state, b"state").unwrap();
    recorded.taken();
    for _ in 0..3 {
        assert_eq!(files.read(&model).unwrap(), b"one");
        assert_eq!(opened(&files, &model), b"one");
    }
    assert_eq!(recorded.taken(), ["a.sql"]);
    // Any other file is read each time.
    assert_eq!(files.read(&state).unwrap(), b"state");
    assert_eq!(opened(&files, &state), b"state");
    assert_eq!(recorded.taken(), ["a.json", "a.json"]);
    // A change made elsewhere is seen once the files are forgotten.
    RealFileSystem.write(&model, b"two").unwrap();
    assert_eq!(files.read(&model).unwrap(), b"one");
    files.forget();
    assert_eq!(files.read(&model).unwrap(), b"two");
    assert_eq!(recorded.taken(), ["a.sql"]);
}

/// `files` and the disk hold `expected` at `path`, a file read before the change.
#[cfg(test)]
fn agree(files: &dyn FileSystem, path: &Path, expected: Option<&[u8]>) {
    let shown = path.display();
    assert_eq!(
        RealFileSystem.read(path).ok().as_deref(),
        expected,
        "{shown}"
    );
    assert_eq!(files.read(path).ok().as_deref(), expected, "{shown}");
}

/// What is not the text of a file is asked of the file system each time.
#[test]
fn mg_req_1355_the_rest_is_asked_of_the_file_system() {
    let dir = empty("once-rest");
    let files = ReadOnce::new(&RealFileSystem, is_sql);
    let (inner, private) = (dir.join("inner"), dir.join("private"));
    files.create_dir_all(&inner).unwrap();
    files.create_private_dir(&private).unwrap();
    assert!(RealFileSystem.exists(&inner).unwrap());
    assert!(RealFileSystem.exists(&private).unwrap());
    assert_eq!(files.list_dir(&dir).unwrap(), [inner.clone(), private]);
    assert!(files.exists(&inner).unwrap());
    let missing = dir.join("missing.sql");
    assert!(!files.exists(&missing).unwrap());
    assert!(files.sync_file(&missing).is_err());
    let back = inner.join("..").join("inner");
    assert_eq!(
        files.canonicalize(&back).unwrap(),
        RealFileSystem.canonicalize(&inner).unwrap()
    );
    let program = dir.join("program");
    files.write_new_program(&program, b"run").unwrap();
    assert_eq!(RealFileSystem.read(&program).unwrap(), b"run");
    #[cfg(unix)]
    {
        let test = ProcessCommand {
            program: "test".to_owned(),
            args: vec!["-x".to_owned(), program.display().to_string()],
            ..ProcessCommand::default()
        };
        assert_eq!(RealProcess.run(&test).unwrap().code, Some(0));
    }
    // A file system without programs of its own writes one as any new file.
    let plain = dir.join("plain");
    let recorded = Recorded::default();
    recorded.write_new_program(&plain, b"run").unwrap();
    assert_eq!(RealFileSystem.read(&plain).unwrap(), b"run");
    let lock = dir.join("lock");
    let held = files.lock(&lock).unwrap();
    assert!(held.is_some());
    assert!(RealFileSystem.lock(&lock).unwrap().is_none());
    drop(held);
    assert!(becomes_free(&files, &lock));
}

/// Whether the lock of `path`, which its holder let go, is free within ten seconds. A test beside
/// this one may be starting a child process: until the child runs its program it has a copy of
/// every open file of this process, and a lock is held until its last copy is closed.
#[cfg(test)]
fn becomes_free(files: &dyn FileSystem, path: &Path) -> bool {
    (0..1000).any(|_| {
        let free = files.lock_existing(path).unwrap().is_some();
        if !free {
            RealClock::new().sleep(Duration::from_millis(10));
        }
        free
    })
}

/// A change, and what the two files then hold.
#[cfg(test)]
type Change = (
    fn(&dyn FileSystem, &Path, &Path),
    Option<&'static [u8]>,
    Option<&'static [u8]>,
);
/// Each change a file system can make to `a` and `b`, which hold `a` and `b`.
#[cfg(test)]
const CHANGES: [Change; 9] = [
    (
        |files, a, _| files.write(a, b"changed").unwrap(),
        Some(b"changed"),
        Some(b"b"),
    ),
    (
        |files, a, _| files.append(a, 1, b"ppended").unwrap(),
        Some(b"appended"),
        Some(b"b"),
    ),
    (
        |files, a, _| {
            let mut stream = files.create(a).unwrap();
            stream.write_all(b"streamed").unwrap();
            stream.flush().unwrap();
        },
        Some(b"streamed"),
        Some(b"b"),
    ),
    (
        |files, a, _| files.remove_file(a).unwrap(),
        None,
        Some(b"b"),
    ),
    (|files, a, b| files.rename(a, b).unwrap(), None, Some(b"a")),
    (
        |files, a, _| files.remove_dir_all(a.parent().unwrap()).unwrap(),
        None,
        None,
    ),
    (
        |files, a, _| {
            let dir = a.parent().unwrap();
            files.rename_dir(dir, &dir.with_extension("moved")).unwrap();
        },
        None,
        None,
    ),
    (
        |files, a, _| assert!(files.write_new(a, b"new").is_err()),
        Some(b"a"),
        Some(b"b"),
    ),
    (
        |files, a, _| {
            files.remove_file(a).unwrap();
            files.write_new(a, b"new").unwrap();
        },
        Some(b"new"),
        Some(b"b"),
    ),
];

#[test]
fn mg_req_1355_a_changed_file_is_read_again() {
    for (at, (change, of_a, of_b)) in CHANGES.iter().enumerate() {
        let dir = empty("once-change").join("code/models");
        RealFileSystem.create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.sql"), dir.join("b.sql"));
        RealFileSystem.write(&a, b"a").unwrap();
        RealFileSystem.write(&b, b"b").unwrap();
        let recorded = Recorded::default();
        let files = ReadOnce::new(&recorded, is_sql);
        files.read(&a).unwrap();
        files.read(&b).unwrap();
        change(&files, &a, &b);
        agree(&files, &a, *of_a);
        agree(&files, &b, *of_b);
        assert!(files.list_dir(dir.parent().unwrap()).is_ok(), "change {at}");
    }
}

/// A parser that counts its calls; it fails on an empty text.
#[derive(Default)]
struct Counted(AtomicUsize);

#[cfg(test)]
impl SqlParser for Counted {
    fn parse(&self, sql: &str) -> Result<String, PortError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        if sql.is_empty() {
            return Err(PortError::Failed(Message::said("empty")));
        }
        Ok(format!("tree of {sql}"))
    }

    fn parse_select_list(&self, expression: &str) -> Result<String, PortError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(format!("list of {expression}"))
    }
}

#[test]
fn mg_req_1355_a_text_is_parsed_once() {
    let counted = Counted::default();
    let parser = ParseOnce::new(&counted);
    for _ in 0..3 {
        assert_eq!(parser.parse("a").unwrap(), "tree of a");
        assert_eq!(parser.parse_select_list("a").unwrap(), "list of a");
    }
    assert_eq!(counted.0.load(Ordering::Relaxed), 2);
    assert_eq!(parser.parse("b").unwrap(), "tree of b");
    assert_eq!(counted.0.load(Ordering::Relaxed), 3);
    // A failure is not kept.
    assert!(parser.parse("").is_err() && parser.parse("").is_err());
    assert_eq!(counted.0.load(Ordering::Relaxed), 5);
    parser.forget();
    parser.parse("a").unwrap();
    parser.parse_select_list("a").unwrap();
    assert_eq!(counted.0.load(Ordering::Relaxed), 7);
}

/// MG-REQ-0528: the disk of a folder is asked of the file system.
#[test]
fn mg_req_0528_files_read_once_tell_their_disk() {
    let recorded = Recorded::default();
    let folder = Path::new("/share");
    let told = ReadOnce::new(&recorded, is_sql).disk(folder);
    assert_eq!(told, recorded.disk(folder));
    assert_eq!(told.encrypted, Some(true));
}
