//! The fault classes the simulator injects (MG-REQ-0161, MG-REQ-0127) and the crash points of
//! a scenario: the port calls that write (MG-REQ-0119).

use std::fmt;

/// A class of fault of MG-REQ-0161. The `simulation` check fails on a class that no scenario
/// injects (MG-REQ-0127).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FaultClass {
    /// A process crash at any step, including between two writes.
    Crash,
    /// An object-store call that fails.
    ObjectStoreError,
    /// An object-store call that waits.
    ObjectStoreLatency,
    /// An object-store read that returns only a prefix of the object.
    ObjectStorePartialResponse,
    /// An object-store write reported as done but lost.
    ObjectStoreLostWrite,
    /// A DuckLake catalog error.
    DuckLakeCatalogError,
    /// A source whose data changes during an extraction.
    SourceChange,
    /// A source that fails during an extraction.
    SourceFailure,
    /// A source that returns partial data during an extraction.
    SourcePartialData,
    /// A clock that jumps.
    ClockJump,
    /// A clock skewed from the others.
    ClockSkew,
    /// Writers and readers that run concurrently.
    ConcurrentWritersAndReaders,
    /// Triggers that fire at the same instant.
    SimultaneousTriggers,
}

impl FaultClass {
    /// Every class, in the order of MG-REQ-0161.
    pub const ALL: [Self; 13] = [
        Self::Crash,
        Self::ObjectStoreError,
        Self::ObjectStoreLatency,
        Self::ObjectStorePartialResponse,
        Self::ObjectStoreLostWrite,
        Self::DuckLakeCatalogError,
        Self::SourceChange,
        Self::SourceFailure,
        Self::SourcePartialData,
        Self::ClockJump,
        Self::ClockSkew,
        Self::ConcurrentWritersAndReaders,
        Self::SimultaneousTriggers,
    ];

    /// The name of the class in the report of a run (MG-REQ-0129.3).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::ObjectStoreError => "object-store-error",
            Self::ObjectStoreLatency => "object-store-latency",
            Self::ObjectStorePartialResponse => "object-store-partial-response",
            Self::ObjectStoreLostWrite => "object-store-lost-write",
            Self::DuckLakeCatalogError => "ducklake-catalog-error",
            Self::SourceChange => "source-change",
            Self::SourceFailure => "source-failure",
            Self::SourcePartialData => "source-partial-data",
            Self::ClockJump => "clock-jump",
            Self::ClockSkew => "clock-skew",
            Self::ConcurrentWritersAndReaders => "concurrent-writers-and-readers",
            Self::SimultaneousTriggers => "simultaneous-triggers",
        }
    }
}

impl fmt::Display for FaultClass {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// A port call that writes, where a process can crash (MG-REQ-0119).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CrashPoint {
    /// `write`, `write_new` or `create` of the file system.
    FileWrite,
    /// `rename` or `rename_dir` of the file system.
    FileRename,
    /// `sync_file` of the file system.
    FileSync,
    /// `create_dir_all` or `create_private_dir` of the file system.
    FileCreateDirectory,
    /// `remove_file` or `remove_dir_all` of the file system.
    FileRemove,
    /// `lock` or `lock_existing` of the file system.
    FileLock,
    /// `put` of the object store.
    ObjectPut,
    /// `put_if` of the object store.
    ObjectPutIf,
    /// `delete` of the object store.
    ObjectDelete,
    /// A statement of a database connection other than a commit, or an attach.
    DatabaseExecute,
    /// `append_arrow` of a database connection.
    DatabaseAppend,
    /// A `COMMIT` of a database connection.
    DatabaseCommit,
}

impl CrashPoint {
    /// Every crash point.
    pub const ALL: [Self; 12] = [
        Self::FileWrite,
        Self::FileRename,
        Self::FileSync,
        Self::FileCreateDirectory,
        Self::FileRemove,
        Self::FileLock,
        Self::ObjectPut,
        Self::ObjectPutIf,
        Self::ObjectDelete,
        Self::DatabaseExecute,
        Self::DatabaseAppend,
        Self::DatabaseCommit,
    ];

    /// The name of the point in the report of a run (MG-REQ-0129.3).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FileWrite => "file-system.write",
            Self::FileRename => "file-system.rename",
            Self::FileSync => "file-system.sync",
            Self::FileCreateDirectory => "file-system.create_dir_all",
            Self::FileRemove => "file-system.remove",
            Self::FileLock => "file-system.lock",
            Self::ObjectPut => "object-store.put",
            Self::ObjectPutIf => "object-store.put_if",
            Self::ObjectDelete => "object-store.delete",
            Self::DatabaseExecute => "database.execute",
            Self::DatabaseAppend => "database.append_arrow",
            Self::DatabaseCommit => "database.commit",
        }
    }
}

impl fmt::Display for CrashPoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}
