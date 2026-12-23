//! Tests of what the commands do inside, on simulated ports.

mod dev;
mod errors;
mod freshness;
mod grouping;
mod guarantee;
mod port_failures;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/runtime/command/example.rs"
));

use mergus_ports::FileSystem as _;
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
