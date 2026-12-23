//! The machine the process runs on.

use std::path::Path;

use mergus_ports::real::{
    RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealKeychain, RealNetwork,
    RealProcess, RealPythonInstaller, RealRandom, RealSpawner, RealSqlParser,
};
use mergus_ports::{Database, Environment};
use mergus_security::Witness;

use super::Ports;
use crate::commands::project::{self, ProjectEnvironment};

/// Calls `work` with the ports of the machine the process runs on, and returns what it
/// returns. The project of the command line of the process sets where its relative locations
/// start and where the cache is (MG-REQ-1550), and every secret value read is remembered, so
/// that [`Ports::guarded`] refuses to write one (MG-REQ-0145).
///
/// # Examples
///
/// ```
/// use mergus_runtime::command::on_this_machine;
///
/// let here = on_this_machine(|ports| ports.environment.current_dir()).unwrap();
/// assert_eq!(here, std::env::current_dir().unwrap());
/// ```
pub fn on_this_machine<T>(work: impl FnOnce(&Ports<'_>) -> T) -> T {
    let random = RealRandom::new();
    let started = ProjectEnvironment {
        inner: &RealEnvironment,
        root: RealEnvironment.current_dir().ok(),
    };
    let database = database(&started);
    // MG-REQ-0278: `ops.duckdb` loads no extension, so it opens without a user cache too.
    let ops_database = database
        .clone()
        .unwrap_or_else(|| RealDatabase::new(Path::new("")));
    let witness = Witness::new();
    let environment = witness.environment(&started);
    let keychain = witness.keychain(&RealKeychain);
    work(&Ports {
        environment: &environment,
        files: &RealFileSystem,
        clock: &RealClock::new(),
        random: &random,
        sql_parser: &RealSqlParser::new(),
        keychain: &keychain,
        database: database.as_ref().map(|database| database as &dyn Database),
        ops_database: Some(&ops_database),
        spawner: &RealSpawner,
        python: &RealPythonInstaller,
        process: &RealProcess,
        network: &RealNetwork::new(),
        witness: Some(&witness),
    })
}

/// The DuckDB of the command run in the environment `started`, `None` without a cache
/// directory.
fn database(started: &dyn Environment) -> Option<RealDatabase> {
    // MG-REQ-1550, MG-REQ-1354.2: the relative locations of the project start at its
    // directory, wherever the command was run; every other path starts where it was.
    let project = project::of_command(started, &RealFileSystem);
    if let Some(root) = &project {
        // A directory that cannot be entered cannot be read either: the command reports it.
        RealDatabase::resolve_from(root).ok();
    }
    // MG-REQ-1550.2: `[cache] location` replaces `mergus/` under the user cache directory.
    let cache = project.and_then(|root| project::cache_of(&RealFileSystem, &root));
    match cache {
        Some(cache) => Some(RealDatabase::caching_in(&cache)),
        None => RealEnvironment
            .cache_dir()
            .map(|cache_dir| RealDatabase::new(&cache_dir)),
    }
}
