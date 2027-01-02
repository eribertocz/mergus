// size: one harness: a machine with every port, and how what it writes is compared
//! What each command gives to an edge (MG-REQ-0116): a machine, the commands called on it with
//! typed arguments, one after the other, and all that each one says, gives and writes, compared
//! whole with a snapshot.

mod authoring;
mod failing;
mod git;
mod keyed;
mod loaded;
mod metrics;
mod raw_first;
mod reading;
mod running;
mod scheduling;
mod upkeep;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mergus_ports::real::{
    RealDatabase, RealEnvironment, RealFileSystem, RealRandom, RealSqlParser,
};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment as _, FileSystem, PortError,
    Random as _, Timestamp,
};
use mergus_runtime::{
    Answer, Argument, Asked, Call, CancelToken, CommandError, Done, Listener, Message, Outcome,
    Person, Ports, Stopped, Transcript,
};
use mergus_sim::{
    ClockFaults, NetworkFaults, SeenDatabase, SimClock, SimEnvironment, SimFileSystem, SimKeychain,
    SimNetwork, SimOperations, SimPythonInstaller, SimRandom, SimSpawner,
};
use serde_json::Value;

use git::Git;
use scheduling::Interrupting;

/// The root of the project.
const ROOT: &str = "/work/shop";

/// 2026-11-22T23:15:14Z, when the machine starts.
const START: i128 = 1_795_389_314_000_000_000;

/// The keys of an event that say which command it is of, and when.
const ENVELOPE: [&str; 5] = ["contract", "contract_version", "run_id", "seq", "ts"];

/// A value by its position.
fn word(value: &str) -> Argument<'_> {
    Argument::Positional(value)
}

/// The option `name` with `value`.
fn option<'a>(name: &'a str, value: &'a str) -> Argument<'a> {
    Argument::Option(name, value)
}

/// The option `name` without a value.
fn flag(name: &str) -> Argument<'_> {
    Argument::Flag(name)
}

/// Calls the command `$command` of `$machine` with the arguments of its request.
macro_rules! ask {
    ($machine:expr, $command:ident, $request:ident $(, $argument:expr)* $(,)?) => {{
        let request = <mergus_runtime::$request as mergus_runtime::Request>::new([$($argument),*]).unwrap();
        let words = mergus_runtime::Request::words(&request).to_vec();
        $machine.call(&words, |ports, call, listener| {
            mergus_runtime::$command(ports, call, &request, listener)
        })
    }};
}
use ask;

/// Compares all that happened on `$machine` with the snapshot `$name`.
macro_rules! assert_story {
    ($machine:expr, $name:literal) => {
        insta::with_settings!({prepend_module_to_snapshot => false, omit_expression => true}, {
            insta::assert_snapshot!($name, $machine.story());
        });
    };
}
use assert_story;

/// Writes down what it hears.
struct Written<'s>(&'s RefCell<String>);

impl Listener for Written<'_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        let mut story = self.0.borrow_mut();
        if let Message::Event(event) = message {
            let mut event = event.value().clone();
            if let Value::Object(members) = &mut event {
                members.retain(|key, _| !ENVELOPE.contains(&key.as_str()));
            }
            writeln!(story, "event {event}").unwrap();
        } else if !matches!(message, Message::Outcome(_)) {
            writeln!(story, "{message:?}").unwrap();
        }
        Ok(())
    }

    fn transcript(&mut self) -> Transcript {
        Transcript::default()
    }

    fn replay(&mut self, _: &Transcript) -> Result<(), CommandError> {
        self.0.borrow_mut().push_str("shown again\n");
        Ok(())
    }
}

/// A person who gives the same answer to every question.
struct Answering(Answer);

impl Person for Answering {
    fn can_answer(&self, _: Asked) -> bool {
        self.0 != Answer::Nothing
    }

    fn answer(&self, _: Asked, _: &CancelToken) -> Answer {
        self.0.clone()
    }
}

/// The place `part` has in the work folder of the project at [`ROOT`] (MG-REQ-0540.1).
pub fn work(part: &str) -> PathBuf {
    let cache = Path::new("/home/ana/.cache").join("mergus");
    mergus_project::work_folder(&cache, Path::new(ROOT)).join(part)
}

/// A machine with a project.
struct Machine {
    /// The files of the project.
    files: SimFileSystem,
    clock: SimClock,
    random: SimRandom,
    keychain: SimKeychain,
    environment: SimEnvironment,
    /// The real directory of operations and of the store.
    directory: PathBuf,
    database: RealDatabase,
    ops: SimOperations,
    git: Git,
    spawner: SimSpawner,
    /// Who answers.
    person: Answering,
    /// Whether Ctrl-C comes before each command does anything.
    cancelled: bool,
    story: RefCell<String>,
    /// The files of the project after the last command, by path.
    seen: BTreeMap<PathBuf, Vec<u8>>,
}

impl Drop for Machine {
    /// A failing test leaves its files to look at.
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = RealFileSystem.remove_dir_all(&self.directory);
        }
    }
}

impl Machine {
    /// A machine whose project holds `entries`, each a path and its text; `<gold>` in a text
    /// is a directory for gold.
    fn new(entries: &[(&str, &str)]) -> Self {
        let cache = RealEnvironment.cache_dir();
        let cache = cache.unwrap_or_else(|| PathBuf::from("/nonexistent"));
        // The temporary directory of the workspace's target directory.
        let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("session-{:016x}", RealRandom::new().next_u64()));
        RealFileSystem
            .create_dir_all(&directory.join("gold"))
            .unwrap();
        let mut machine = Self {
            files: SimFileSystem::new(),
            clock: SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default()),
            random: SimRandom::new(7),
            keychain: SimKeychain::new(),
            environment: SimEnvironment::new([("PATH", "/usr/bin"), git::MENURA], None)
                .with_current_dir(ROOT)
                .with_cache_dir("/home/ana/.cache"),
            ops: SimOperations::in_file(
                Box::new(RealDatabase::new(&cache)),
                &directory.join("operations.sqlite"),
            ),
            database: RealDatabase::new(&cache),
            directory,
            git: Git::on_main(),
            spawner: SimSpawner::default(),
            person: Answering(Answer::Nothing),
            cancelled: false,
            story: RefCell::default(),
            seen: BTreeMap::new(),
        };
        machine.files.create_dir_all(Path::new(ROOT)).unwrap();
        for (path, text) in entries {
            machine.write(path, text);
        }
        machine
    }

    /// Whether its DuckDB has DuckLake, which a run that publishes needs. In CI it must.
    fn has_lake(&self) -> bool {
        let mut connection = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        let probe = DuckLakeCatalog {
            alias: "probe".to_owned(),
            metadata: format!("sqlite:{}", self.directory.join("probe.sqlite").display()),
            data_path: format!("{}/", self.directory.join("probe").display()),
            encrypted: false,
            writer: None,
        };
        match connection.attach_ducklake(&probe, &mergus_ports::DuckLakeAccess::default()) {
            Ok(()) => true,
            Err(error @ PortError::ExtensionUnavailable { .. }) => {
                assert!(RealEnvironment.var("CI").is_none(), "{error}");
                false
            }
            Err(error) => panic!("{error}"),
        }
    }

    /// Writes `text` to the file `path` of the project, which is not part of the story.
    fn write(&mut self, path: &str, text: &str) {
        let path = Path::new(ROOT).join(path);
        let text = text.replace("<gold>", &self.gold());
        self.files.create_dir_all(path.parent().unwrap()).unwrap();
        self.files.write(&path, text.as_bytes()).unwrap();
        self.seen = self.project();
    }

    /// Copies the files of `from` to `to`.
    fn copy(&self, from: &Path, to: &Path) {
        for (path, bytes) in files_of(&self.files, from) {
            let copy = to.join(path.strip_prefix(from).unwrap());
            self.files.create_dir_all(copy.parent().unwrap()).unwrap();
            self.files.write(&copy, &bytes).unwrap();
        }
    }

    /// The directory of gold, as `code/project.toml` writes it.
    fn gold(&self) -> String {
        let gold = self.directory.join("gold").display().to_string();
        gold.replace('\\', "/")
    }

    /// The files of the project, without what Mergus keeps in `mergus/`.
    fn project(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = files_of(&self.files, Path::new(ROOT));
        files.retain(|path, _| !path.starts_with(Path::new(ROOT).join("mergus")));
        files
    }

    /// Calls `command`, whose request is `words`, and writes down what it does; returns how it
    /// ended.
    fn call(
        &mut self,
        words: &[String],
        command: impl FnOnce(&Ports<'_>, &Call<'_>, &mut Written<'_>) -> Result<Done, Stopped>,
    ) -> Done {
        let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
        let call = Call {
            person: Some(&self.person),
            ..Call::default()
        };
        if self.cancelled {
            call.cancel.cancel();
        }
        writeln!(self.story.borrow_mut(), "\n$ {}", words.join(" ")).unwrap();
        // Its files are seen once its databases are closed.
        let ended = {
            let ports = Ports {
                environment: &self.environment,
                files: &self.files,
                clock: &self.clock,
                random: &self.random,
                sql_parser: &RealSqlParser::new(),
                keychain: &self.keychain,
                database: Some(&SeenDatabase::at_once(&self.database, &self.files)),
                ops_database: Some(&SeenDatabase::new(&self.ops, &self.files)),
                spawner: &Interrupting(&self.spawner, call.cancel.clone()),
                python: &SimPythonInstaller::new(&self.files),
                process: &self.git,
                network: &SimNetwork::new(7, NetworkFaults::default(), clock.into()),
                witness: None,
            };
            command(&ports, &call, &mut Written(&self.story))
        };
        let done = ended.unwrap_or_else(|stopped| *stopped.0);
        self.tell(&done);
        done
    }

    /// Writes down how a command ended, and the files it changed.
    fn tell(&mut self, done: &Done) {
        let mut story = self.story.borrow_mut();
        for diagnostic in &done.diagnostics {
            writeln!(story, "{diagnostic:?}").unwrap();
        }
        match &done.outcome {
            Some(Outcome::Document(document)) => {
                writeln!(story, "document {:#}", document.value()).unwrap();
            }
            Some(outcome) => writeln!(story, "{outcome:#?}").unwrap(),
            None => {}
        }
        writeln!(story, "exit code {}", done.exit_code).unwrap();
        let now = self.project();
        for (path, bytes) in &now {
            if self.seen.get(path) != Some(bytes) {
                let text = String::from_utf8_lossy(bytes);
                writeln!(story, "--- {}\n{text}", shown(path)).unwrap();
            }
        }
        for path in self.seen.keys().filter(|path| !now.contains_key(*path)) {
            writeln!(story, "--- {} is no more", shown(path)).unwrap();
        }
        drop(story);
        self.seen = now;
    }

    /// All that happened, with a name in place of what changes from one machine, or one version,
    /// to another: the directories, the version of Mergus and the hashes.
    fn story(&self) -> String {
        let story = self
            .story
            .borrow()
            .replace("\\\\\\\\", "/")
            .replace("\\\\", "/");
        let directory = self.directory.display().to_string().replace('\\', "/");
        let story = story
            .replace(&directory, "<directory>")
            .replace(env!("CARGO_PKG_VERSION"), "<version>");
        named_hashes(&without_sizes(&story))
    }
}

/// The files under the directory `root`, by path.
fn files_of(files: &dyn FileSystem, root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for path in files.list_dir(&folder).unwrap_or_default() {
            match files.read(&path) {
                Ok(bytes) => drop(found.insert(path, bytes)),
                Err(_) => folders.push(path),
            }
        }
    }
    found
}

/// `path` with `/` on every system.
fn shown(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// `text` without the sizes of files, which change with the version of DuckDB.
fn without_sizes(text: &str) -> String {
    let mut parts = text.split("\"bytes\":");
    let mut kept = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        kept.push_str("\"bytes\":<size>");
        kept.push_str(part.trim_start_matches(|it: char| it.is_ascii_digit()));
    }
    kept
}

/// `text` with each hash, 64 hexadecimal digits, named by its order.
fn named_hashes(text: &str) -> String {
    let mut names: Vec<&str> = Vec::new();
    let mut named = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(|it: char| it.is_ascii_hexdigit()) {
        let digits = &rest[start..];
        let end = digits
            .find(|it: char| !it.is_ascii_hexdigit())
            .unwrap_or(digits.len());
        named.push_str(&rest[..start]);
        let hash = &digits[..end];
        if end == 64 {
            let at = names
                .iter()
                .position(|name| *name == hash)
                .unwrap_or_else(|| {
                    names.push(hash);
                    names.len() - 1
                });
            write!(named, "<hash {at}>").unwrap();
        } else {
            named.push_str(hash);
        }
        rest = &digits[end..];
    }
    named + rest
}
