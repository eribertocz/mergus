//! Tests of what the commands do inside, on simulated ports.

mod dev;
mod diagnostics;
mod errors;
mod freshness;
mod grouping;
mod guarantee;
mod hidden;
mod language;
mod listener;
mod loads;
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

use mergus_contracts::hash::sha256_hex;
use mergus_ops::{OpsPlace, OpsSettings};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealRandom};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Environment as _, FileSystem as _, PortError,
    Random as _,
};
use mergus_sim::{SimEnvironment, SimFileSystem, SimOperations};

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

/// Operations in one real SQLite file, for a project on simulated files.
struct FileOps {
    folder: PathBuf,
    engine: SimOperations,
}

impl Drop for FileOps {
    /// A failing test leaves its files to look at.
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = RealFileSystem.remove_dir_all(&self.folder);
        }
    }
}

impl FileOps {
    fn new() -> Self {
        // The temporary directory of the workspace's target directory.
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("runtime-ops-{:016x}", RealRandom::new().next_u64()));
        RealFileSystem.create_dir_all(&folder).unwrap();
        let cache = RealEnvironment.cache_dir();
        let database = RealDatabase::new(&cache.unwrap_or_else(|| folder.clone()));
        let file = folder.join("operations.sqlite");
        Self {
            engine: SimOperations::in_file(Box::new(database), &file),
            folder,
        }
    }
}

impl Database for FileOps {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.engine.connect(location)
    }

    fn connect_own(&self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.engine.connect_own()
    }
}

/// The operations of the project at `root`, and its work folder in the cache of [`environment`].
fn operations(root: &Path) -> OpsSettings {
    let folder = &sha256_hex(root.display().to_string().as_bytes())[..16];
    let work = Path::new("/home/ana/.cache/mergus/work").join(folder);
    OpsSettings::new(OpsPlace::in_project(root), work, None)
}
