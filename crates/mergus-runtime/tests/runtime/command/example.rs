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

/// Calls `example` with the ports of a project with one model, a caller with nobody to ask
/// and a listener.
fn on_a_project(example: impl FnOnce(&Ports<'_>, &Call<'_>, &mut Events)) {
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealSqlParser};
    use mergus_ports::{Environment as _, FileSystem, Timestamp};
    use mergus_sim::{
        ClockFaults, NetworkFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain,
        SimNetwork, SimOperations, SimProcess, SimPythonInstaller, SimRandom, SimSpawner,
    };

    let files = SimFileSystem::new();
    let root = Path::new("/work/shop");
    assert!(files.create_dir_all(&root.join("code/models")).is_ok());
    for (path, text) in [
        ("code/project.toml", "name = \"shop\"\n"),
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
    let database = RealDatabase::new(Path::new(""));
    // Operations in SQLite needs the extensions of the user cache; it is forgotten at the end.
    let cache = RealEnvironment.cache_dir().unwrap_or_default();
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
