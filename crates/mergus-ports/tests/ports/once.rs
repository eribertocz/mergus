//! MG-REQ-1355.1: a file is read once and a text parsed once, until the file changes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, ParseOnce, PortError, ReadOnce, SeekRead, SqlParser};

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

/// What `files` and the disk hold at `path` is the same, the file read before the change.
#[cfg(test)]
fn agree(files: &dyn FileSystem, path: &Path) {
    match RealFileSystem.read(path) {
        Ok(contents) => assert_eq!(files.read(path).unwrap(), contents, "{}", path.display()),
        Err(_) => assert!(files.read(path).is_err(), "{}", path.display()),
    }
}

#[test]
fn mg_req_1355_a_changed_file_is_read_again() {
    type Change = fn(&dyn FileSystem, &Path, &Path);
    let changes: [Change; 9] = [
        |files, a, _| files.write(a, b"changed").unwrap(),
        |files, a, _| files.append(a, 1, b"ppended").unwrap(),
        |files, a, _| {
            let mut stream = files.create(a).unwrap();
            stream.write_all(b"streamed").unwrap();
            stream.flush().unwrap();
        },
        |files, a, _| files.remove_file(a).unwrap(),
        |files, a, b| files.rename(a, b).unwrap(),
        |files, a, _| files.remove_dir_all(a.parent().unwrap()).unwrap(),
        |files, a, _| {
            let dir = a.parent().unwrap();
            files.rename_dir(dir, &dir.with_extension("moved")).unwrap();
        },
        |files, a, _| assert!(files.write_new(a, b"new").is_err()),
        |files, a, _| {
            files.remove_file(a).unwrap();
            files.write_new(a, b"new").unwrap();
        },
    ];
    for (at, change) in changes.iter().enumerate() {
        let dir = empty("once-change").join("models");
        RealFileSystem.create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.sql"), dir.join("b.sql"));
        RealFileSystem.write(&a, b"a").unwrap();
        RealFileSystem.write(&b, b"b").unwrap();
        let recorded = Recorded::default();
        let files = ReadOnce::new(&recorded, is_sql);
        files.read(&a).unwrap();
        files.read(&b).unwrap();
        change(&files, &a, &b);
        agree(&files, &a);
        agree(&files, &b);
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
            return Err(PortError::Failed("empty".to_owned()));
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
