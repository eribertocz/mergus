//! MG-REQ-0707.1: `plan` and `ls changed` find the results in work without reading their rows.

use std::io::{Read, Result as IoResult, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mergus_ports::{Entry, FileSystem, PortError, SeekRead};
use mergus_sim::{SimFileSystem, WrittenModel};

use super::publish::run_on;
use super::{declare, extended, project, storing};

/// The simulated file system, which counts the bytes read of the result files.
struct Counting {
    files: SimFileSystem,
    read: Arc<AtomicU64>,
}

/// A result file whose bytes read are counted.
struct Counted {
    file: Box<dyn SeekRead>,
    read: Arc<AtomicU64>,
}

impl Read for Counted {
    fn read(&mut self, buffer: &mut [u8]) -> IoResult<usize> {
        let count = self.file.read(buffer)?;
        self.read.fetch_add(count as u64, Ordering::SeqCst);
        Ok(count)
    }
}

impl Seek for Counted {
    fn seek(&mut self, to: SeekFrom) -> IoResult<u64> {
        self.file.seek(to)
    }
}

impl FileSystem for Counting {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        let bytes = self.files.read(path)?;
        if path.ends_with("result.arrow") {
            self.read.fetch_add(bytes.len() as u64, Ordering::SeqCst);
        }
        Ok(bytes)
    }
    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let file = self.files.open(path)?;
        if !path.ends_with("result.arrow") {
            return Ok(file);
        }
        let read = Arc::clone(&self.read);
        Ok(Box::new(Counted { file, read }))
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write(path, contents)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_file(path)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.files.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.files.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.files.exists(path)
    }
    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        self.files.entry(path)
    }
}

/// Few and many rows, in one batch each, so that both files end in the same way.
const FEW: &str = "SELECT range AS id FROM range(10)";
const MANY: &str = "SELECT range AS id FROM range(2000)";

/// The bytes of the kept result of the model `orders`, that `mergus <args>` reads.
fn read_by(args: &[&str], orders: &str) -> u64 {
    let files = storing(project(&[("code/project.toml", "name = \"sales\"\n")]));
    let orders = WrittenModel::sql("intermediate.orders", &[], &["id: int64"], orders);
    declare(&files, &[orders]);
    let database = extended();
    let ran = run_on(&files, &database, 7, &["run"]);
    assert_eq!(ran.exit, 0, "{ran:?}");
    let files = Counting {
        files,
        read: Arc::default(),
    };
    let outcome = run_on(&files, &database, 8, args);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    // The result was found.
    assert!(
        !outcome.stdout.contains("compute intermediate.orders"),
        "{outcome:?}"
    );
    assert!(
        !outcome.stdout.contains("intermediate.orders: changed"),
        "{outcome:?}"
    );
    files.read.load(Ordering::SeqCst)
}

#[test]
fn mg_req_0707_plan_reads_no_rows_of_a_result() {
    for args in [&["plan"][..], &["ls", "changed"]] {
        let few = read_by(args, FEW);
        assert!(few > 0, "{args:?}");
        assert_eq!(few, read_by(args, MANY), "{args:?}");
    }
    // Without `changed` a list needs no result.
    assert_eq!(read_by(&["ls", "intermediate.orders"], FEW), 0);
}
