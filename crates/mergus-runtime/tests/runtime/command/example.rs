// What the examples of `mergus_runtime::command` share: a small project on simulated ports.

#[allow(unused_imports, reason = "an example need not use each name")]
use mergus_runtime::*;
#[allow(unused_imports, reason = "an example need not use each name")]
use std::path::Path;

/// What an example hears: the type of each event.
#[derive(Default)]
struct Events(Vec<String>);

impl Listener for Events {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if let Message::Event(event) = message {
            self.0.push(event.value()["type"].to_string());
        }
        Ok(())
    }

    fn transcript(&mut self) -> Transcript {
        Transcript::default()
    }

    fn replay(&mut self, _: &Transcript) -> Result<(), CommandError> {
        Ok(())
    }
}

/// A new directory of the computer for the store of the project, which DuckDB itself writes, removed
/// once it is dropped.
struct Place(std::path::PathBuf);

impl Place {
    fn new() -> Self {
        use mergus_ports::{FileSystem as _, Random as _};
        let files = mergus_ports::real::RealFileSystem;
        let name = format!(
            "mergus-example-{:016x}",
            mergus_ports::real::RealRandom::new().next_u64()
        );
        // The tests of the documentation have no folder of their own.
        let base = option_env!("CARGO_TARGET_TMPDIR");
        let base = base.unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/tmp"));
        let place = std::path::Path::new(base).join(name);
        assert!(files.create_dir_all(&place).is_ok());
        Self(place)
    }

    /// `code/project.toml`, whose store is here.
    fn project(&self) -> String {
        let place = self.0.display();
        format!("name = \"shop\"\n[warehouse]\nlocation = '{place}'\n")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        use mergus_ports::FileSystem as _;
        let _ = mergus_ports::real::RealFileSystem.remove_dir_all(&self.0);
    }
}

// size: one project, a file a line
/// Calls `example` with the ports of a project with one model, a caller with nobody to ask
/// and a listener.
fn on_a_project(example: impl FnOnce(&Ports<'_>, &Call<'_>, &mut Events)) {
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealSqlParser};
    use mergus_ports::{Environment as _, FileSystem, Timestamp};
    use mergus_sim::{
        ClockFaults, NetworkFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain,
        SimNetwork, SimOperations, SimProcess, SimPythonInstaller, SimRandom, SimSpawner,
    };

    let place = Place::new();
    let files = SimFileSystem::new();
    let root = Path::new("/work/shop");
    assert!(files.create_dir_all(&root.join("code/models")).is_ok());
    for (path, text) in [
        ("code/project.toml", place.project().as_str()),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
    ] {
        assert!(files.write(&root.join(path), text.as_bytes()).is_ok());
    }
    let environment = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None)
        .with_current_dir(root)
        .with_cache_dir("/home/ana/.cache");
    let start = Timestamp::from_unix_nanos(1_795_389_314_000_000_000);
    let clock = SimClock::new(7, start, ClockFaults::default());
    let network_clock = SimClock::new(7, start, ClockFaults::default());
    // The store and the operations need the extensions of the user cache; they are forgotten at the
    // end.
    let cache = RealEnvironment.cache_dir().unwrap_or_default();
    let database = RealDatabase::new(&cache);
    let operations = SimOperations::in_memory(Box::new(RealDatabase::new(&cache)));
    example(
        &Ports {
            environment: &environment,
            files: &files,
            clock: &clock,
            random: &SimRandom::new(7),
            sql_parser: &RealSqlParser::new(),
            keychain: &SimKeychain::new(),
            database: Some(&database),
            ops_database: Some(&operations),
            spawner: &SimSpawner::default(),
            python: &SimPythonInstaller::new(&files),
            process: &SimProcess::new(),
            network: &SimNetwork::new(7, NetworkFaults::default(), network_clock.into()),
            witness: None,
        },
        &Call::default(),
        &mut Events::default(),
    );
}
