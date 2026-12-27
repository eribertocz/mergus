//! Tests of what the commands do inside, on simulated ports.

mod dev;
mod diagnostics;
mod diff;
mod errors;
mod freshness;
mod grouping;
mod guarantee;
mod hidden;
mod language;
mod listener;
mod pii_key;
mod port_failures;
mod project_files;
mod schedule_world;
mod waiting;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/runtime/command/example.rs"
));

use std::path::PathBuf;

use mergus_ports::real::{RealDatabase, RealFileSystem, RealRandom};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem as _, PortError, Random as _,
};
use mergus_sim::{SimEnvironment, SimFileSystem};

/// The root of the simulated project.
const ROOT: &str = "/work/sales";

/// The wall-clock time the simulated clock starts at: 2026-11-22T23:15:14.123456Z, rounded
/// down.
const START: i128 = 1_795_389_314_123_000_456;

/// Returns a simulated file system holding `entries`, given relative to [`ROOT`].
fn project(entries: &[(&str, &str)]) -> SimFileSystem {
    let files = SimFileSystem::new();
    files.create_dir_all(Path::new(ROOT)).unwrap();
    for (path, contents) in entries {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, contents.as_bytes()).unwrap();
    }
    files
}

/// The environment of a machine whose current directory is [`ROOT`].
fn environment() -> SimEnvironment {
    SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None)
        .with_current_dir(ROOT)
        .with_cache_dir("/home/ana/.cache")
}

/// An ops database in one real file, for a project on simulated files.
struct FileOps {
    file: PathBuf,
    database: RealDatabase,
}

impl Drop for FileOps {
    /// A failing test leaves its files to look at.
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = RealFileSystem.remove_dir_all(self.file.parent().unwrap());
        }
    }
}

impl FileOps {
    fn new() -> Self {
        // The temporary directory of the workspace's target directory.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("runtime-ops-{:016x}", RealRandom::new().next_u64()));
        RealFileSystem.create_dir_all(&dir).unwrap();
        Self {
            file: dir.join("ops.duckdb"),
            database: RealDatabase::new(&dir),
        }
    }
}

impl Database for FileOps {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.database
            .connect(&DatabaseLocation::File(self.file.clone()))
    }
}
