//! A computer with a project on real files, and a PostgreSQL that needs no server.

use std::path::PathBuf;

use mergus_ports::real::{RealClock, RealEnvironment, RealFileSystem, RealRandom, RealSqlParser};
use mergus_ports::{
    Database as _, DatabaseLocation, Environment as _, Extension, FileSystem as _, PortError,
};
use mergus_runtime::{
    Answer, Asked, Call, CancelToken, CommandError, Done, Listener, Message, Person, Ports,
    Transcript, perform,
};
use mergus_security::SecretRef;
use mergus_sim::{
    ClockFaults, NetworkFaults, SimClock, SimEnvironment, SimKeychain, SimNetwork, SimProcess,
    SimPythonInstaller, SimSpawner,
};
use serde_json::Value;

use crate::server::{CONNECTION, PASSWORD, Server};

/// A machine with a project that publishes one table, and an empty server.
pub(crate) struct Machine {
    pub(crate) folder: PathBuf,
    pub(crate) server: Server,
    environment: SimEnvironment,
    /// What a person answers.
    pub(crate) answer: Answer,
    /// Whether its clock does not wait.
    pub(crate) is_hurried: bool,
    /// Every event of the last command.
    pub(crate) events: Vec<Value>,
}

impl Machine {
    /// `None` where the extensions of DuckDB cannot be had.
    pub(crate) fn new(name: &str) -> Option<Self> {
        let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), name);
        let server = Server::new(&folder.join("server"));
        for part in ["server", "shop/code/models/gold/shop"] {
            RealFileSystem.create_dir_all(&folder.join(part)).unwrap();
        }
        let mut session = server.connect(&DatabaseLocation::InMemory).unwrap();
        for extension in [Extension::Sqlite, Extension::DuckLake] {
            match session.load_extension(extension) {
                Err(error @ PortError::ExtensionUnavailable { .. }) => {
                    assert!(RealEnvironment.var("CI").is_none(), "{error}");
                    return None;
                }
                loaded => loaded.unwrap(),
            }
        }
        let secret = SecretRef::from_name("lake").unwrap().variable();
        let secret = [(secret.as_str(), CONNECTION)];
        let machine = Self {
            environment: SimEnvironment::new(secret, None)
                .with_current_dir(folder.join("shop"))
                .with_cache_dir(folder.join("cache")),
            folder,
            server,
            answer: Answer::Nothing,
            is_hurried: false,
            events: Vec::new(),
        };
        machine.write("code/project.toml", "name = \"shop\"\n");
        machine.write(
            "code/models/gold/shop/orders.model.yaml",
            "pauta: 1\nname: gold.shop.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
        );
        machine.write("code/models/gold/shop/orders.sql", "SELECT 1 AS id\n");
        Some(machine)
    }

    /// Writes the file `path` of the project.
    pub(crate) fn write(&self, path: &str, text: &str) {
        let path = self.folder.join("shop").join(path);
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }

    /// The text of `code/project.toml`.
    pub(crate) fn project(&self) -> String {
        let bytes = RealFileSystem.read(&self.folder.join("shop/code/project.toml"));
        String::from_utf8(bytes.unwrap()).unwrap()
    }

    /// Performs the command `words`.
    pub(crate) fn does(&mut self, words: &str) -> Done {
        let clock = RealClock::new();
        let now = mergus_ports::Clock::now(&clock);
        let [sim, hurried] = [(); 2].map(|()| SimClock::new(7, now, ClockFaults::default()));
        let ports = Ports {
            environment: &self.environment,
            files: &RealFileSystem,
            clock: if self.is_hurried { &hurried } else { &clock },
            random: &RealRandom::new(),
            sql_parser: &RealSqlParser::new(),
            keychain: &SimKeychain::new(),
            database: Some(&self.server),
            ops_database: Some(&self.server),
            spawner: &SimSpawner::default(),
            python: &SimPythonInstaller::new(&RealFileSystem),
            process: &SimProcess::new(),
            network: &SimNetwork::new(7, NetworkFaults::default(), sim.into()),
            witness: None,
        };
        let person = Answering(self.answer.clone());
        let call = Call {
            person: Some(&person),
            ..Call::default()
        };
        let words: Vec<String> = words.split(' ').map(str::to_owned).collect();
        self.events.clear();
        let done = perform(&ports, &call, &words, &mut Hearing(&mut self.events));
        done.unwrap_or_else(|stopped| *stopped.0)
    }

    /// Performs `words`, which end well and say nothing to put right.
    pub(crate) fn runs(&mut self, words: &str) -> Done {
        let done = self.does(words);
        let told = (done.exit_code, &done.diagnostics);
        assert_eq!(told, (0, &Vec::new()), "{words}: {:?}", self.events);
        done
    }

    /// The code and the text of what refuses `words`.
    pub(crate) fn refused(&mut self, words: &str) -> (String, String) {
        let done = self.does(words);
        assert_ne!(done.exit_code, 0, "{words}");
        let told = format!("{:?}{:?}", done.diagnostics, self.events);
        assert!(!told.contains(PASSWORD), "{told}");
        let first = done.diagnostics.first().unwrap();
        (first.code.to_string(), first.message.to_string())
    }

    /// The member `name` of the `result` of the last command.
    pub(crate) fn result(&self, name: &str) -> Option<&Value> {
        let finished = self.events.iter().rev();
        let mut results = finished.filter_map(|event| event.pointer("/result"));
        results.find_map(|result| result.get(name))
    }
}

/// A person who gives one answer to every question.
struct Answering(Answer);

impl Person for Answering {
    fn can_answer(&self, _: Asked) -> bool {
        self.0 != Answer::Nothing
    }

    fn answer(&self, _: Asked, _: &CancelToken) -> Answer {
        self.0.clone()
    }
}

/// Keeps the events that it hears.
struct Hearing<'a>(&'a mut Vec<Value>);

impl Listener for Hearing<'_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if let Message::Event(event) = message {
            self.0.push(event.value().clone());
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
