//! Process crashes at a chosen step: every port call wrapped by a [`SimCrash`] is one step,
//! so a crash can fall between any two writes.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mergus_ports::{Entry, FileLock, FileSystem, ObjectStore, PortError, SeekRead};

use crate::rng::{SimRng, lock};

#[derive(Debug)]
struct State {
    taken: u64,
    crashed: bool,
}

/// Where the process dies. Each call of a port it wraps takes one step, counted from 0
/// across every wrapped port. The call of the crash step fails before it does anything, as
/// if the process died just before it, and so does every later call: the process is gone.
/// What the calls before it wrote stays in the wrapped ports.
#[derive(Debug)]
pub struct SimCrash {
    at: Option<u64>,
    state: Mutex<State>,
}

impl SimCrash {
    /// Returns a crash at step `step`.
    #[must_use]
    pub const fn at(step: u64) -> Self {
        Self::new(Some(step))
    }

    /// Returns a crash that never happens.
    #[must_use]
    pub const fn never() -> Self {
        Self::new(None)
    }

    /// Returns a crash at a step below `steps` drawn from `seed`, or one that never happens
    /// when `steps` is 0.
    #[must_use]
    pub fn drawn(seed: u64, steps: u64) -> Self {
        let step = SimRng::new(seed).below(steps);
        Self::new((steps > 0).then_some(step))
    }

    const fn new(at: Option<u64>) -> Self {
        Self {
            at,
            state: Mutex::new(State {
                taken: 0,
                crashed: false,
            }),
        }
    }

    /// Returns the step the process dies at, if it does.
    #[must_use]
    pub const fn step(&self) -> Option<u64> {
        self.at
    }

    /// Returns whether the process has died.
    #[must_use]
    pub fn crashed(&self) -> bool {
        lock(&self.state).crashed
    }

    /// Takes one step for a call of `what`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] at the crash step and after it.
    pub fn enter(&self, what: &str) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        let step = state.taken;
        state.taken = state.taken.saturating_add(1);
        state.crashed |= self.at == Some(step);
        match self.at {
            Some(at) if state.crashed => Err(PortError::Failed(format!(
                "simulated crash: the process died before step {at}; refused {what}"
            ))),
            _ => Ok(()),
        }
    }
}

/// An object store whose calls take the steps of a [`SimCrash`].
pub struct CrashingObjectStore {
    inner: Arc<dyn ObjectStore>,
    crash: Arc<SimCrash>,
}

impl CrashingObjectStore {
    /// Returns `inner`, whose calls take the steps of `crash`.
    #[must_use]
    pub fn new(inner: Arc<dyn ObjectStore>, crash: Arc<SimCrash>) -> Self {
        Self { inner, crash }
    }
}

impl ObjectStore for CrashingObjectStore {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        self.crash.enter(&format!("get `{key}`"))?;
        self.inner.get(key)
    }

    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        self.crash.enter(&format!("put `{key}`"))?;
        self.inner.put(key, bytes)
    }

    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        self.crash.enter(&format!("put `{key}`"))?;
        self.inner.put_if(key, bytes, expected)
    }

    fn delete(&self, key: &str) -> Result<(), PortError> {
        self.crash.enter(&format!("remove `{key}`"))?;
        self.inner.delete(key)
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        self.crash.enter(&format!("list `{prefix}`"))?;
        self.inner.list(prefix)
    }
}

/// A file system whose calls take the steps of a [`SimCrash`]. A stream from
/// [`FileSystem::create`] takes one step when it is created.
pub struct CrashingFileSystem {
    inner: Arc<dyn FileSystem>,
    crash: Arc<SimCrash>,
}

impl CrashingFileSystem {
    /// Returns `inner`, whose calls take the steps of `crash`.
    #[must_use]
    pub fn new(inner: Arc<dyn FileSystem>, crash: Arc<SimCrash>) -> Self {
        Self { inner, crash }
    }

    fn enter(&self, operation: &str, path: &Path) -> Result<(), PortError> {
        self.crash
            .enter(&format!("{operation} `{}`", path.display()))
    }
}

impl FileSystem for CrashingFileSystem {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.enter("read", path)?;
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.enter("open", path)?;
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        self.enter("create", path)?;
        self.inner.create(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.enter("write", path)?;
        self.inner.write(path, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.enter("write", path)?;
        self.inner.write_new(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.enter("lock", path)?;
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.enter("remove", path)?;
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.enter("remove", path)?;
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.enter("rename", from)?;
        self.inner.rename(from, to)
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.enter("rename", from)?;
        self.inner.rename_dir(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.enter("create", path)?;
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.enter("list", path)?;
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.enter("check", path)?;
        self.inner.exists(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        self.enter("check", path)?;
        self.inner.entry(path)
    }
}
