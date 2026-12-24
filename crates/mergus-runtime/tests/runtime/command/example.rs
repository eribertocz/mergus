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
    use mergus_ports::real::{RealDatabase, RealSqlParser};
    use mergus_ports::{FileSystem, Timestamp};
    use mergus_sim::{
        ClockFaults, NetworkFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain,
        SimNetwork, SimProcess, SimPythonInstaller, SimRandom, SimSpawner,
    };

    let files = SimFileSystem::new();
    let root = Path::new("/work/shop");
    assert!(files.create_dir_all(&root.join("models")).is_ok());
    for (path, text) in [
        ("project.toml", "name = \"shop\"\n"),
        ("models/orders.sql", "SELECT 1 AS id\n"),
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
    example(
        &Ports {
            environment: &environment,
            files: &files,
            clock: &clock,
            random: &SimRandom::new(7),
            sql_parser: &RealSqlParser::new(),
            keychain: &SimKeychain::new(),
            database: Some(&database),
            ops_database: None,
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
