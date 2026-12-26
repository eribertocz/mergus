//! A machine with a small project, whose clock is simulated, whose programs write what the test
//! says, and whose server only remembers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mergus_ports::real::RealSqlParser;
use mergus_ports::{
    Child, Clock as _, FileSystem as _, PortError, ProcessCommand, Random, Spawner, Timestamp,
};
use mergus_runtime::{
    ActionRequest, Answer, Asked, Call, CancelToken, CommandError, Done, Interface, ListenError,
    Listener, Listening, LiveEvent, Message, Offer, Outcome, Person, Ports, Served, Transcript,
    perform,
};
use mergus_sim::{
    ClockFaults, NetworkFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimNetwork,
    SimProcess, SimPythonInstaller,
};
use serde_json::Value;

/// The root of the project.
pub const ROOT: &str = "/work/shop";

/// The private files of the servers of a project.
pub const PLACE: &str = ".mergus/work/ui";

/// 2026-11-22T23:15:14Z, when the machine starts.
const START: i128 = 1_795_389_314_000_000_000;

pub struct Machine {
    pub files: Arc<SimFileSystem>,
    pub site: Site,
    pub spawner: Programs,
    environment: SimEnvironment,
    clock: SimClock,
}

impl Machine {
    /// A machine with the variables `variables` and a project with one model and the environment
    /// `dev`.
    pub fn new(variables: &[(&str, &str)]) -> Self {
        let files = Arc::new(SimFileSystem::new());
        let start = Timestamp::from_unix_nanos(START);
        let machine = Self {
            spawner: Programs {
                files: Arc::clone(&files),
                started: Mutex::default(),
                next: Mutex::default(),
            },
            files,
            site: Site::default(),
            environment: SimEnvironment::new(variables.iter().copied(), None)
                .with_current_dir(ROOT)
                .with_cache_dir("/home/ana/.cache"),
            clock: SimClock::new(7, start, ClockFaults::default()),
        };
        machine.write(
            "project.toml",
            "name = \"shop\"\n\n[environments.dev.gold]\nprofile = \"local\"\nlocation = \"dev\"\n",
        );
        machine.write("models/orders.sql", "SELECT 1 AS id\n");
        machine
    }

    /// Writes the file `path` of the project.
    pub fn write(&self, path: &str, text: &str) {
        let path = Path::new(ROOT).join(path);
        self.files.create_dir_all(path.parent().unwrap()).unwrap();
        self.files.write(&path, text.as_bytes()).unwrap();
    }

    /// The name and the text of each private file of the server that starts with `prefix`.
    pub fn private(&self, prefix: &str) -> Vec<(String, String)> {
        let place = Path::new(ROOT).join(PLACE);
        let listed = self.files.list_dir(&place).unwrap_or_default();
        let named = listed.into_iter().filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_owned();
            // One that is removed meanwhile is not there.
            let text = String::from_utf8(self.files.read(&path).ok()?).unwrap();
            name.starts_with(prefix).then_some((name, text))
        });
        named.collect()
    }

    /// The seconds since the machine started.
    pub fn seconds(&self) -> u64 {
        self.clock.monotonic().elapsed().as_secs()
    }

    /// Waits for `happened`, on the clock of this computer, as other threads make it happen.
    pub fn until(&self, happened: impl Fn() -> bool) {
        let clock = mergus_ports::real::RealClock::new();
        let start = clock.monotonic().elapsed();
        while !happened() {
            let waited = clock.monotonic().elapsed().saturating_sub(start);
            assert!(waited < Duration::from_secs(20), "it did not happen");
            clock.sleep(Duration::from_millis(1));
        }
    }

    /// Performs the command `words`. At each wait for the person, `next` is called: true is a
    /// press of Enter, and false is Ctrl-C.
    pub fn ui(&self, words: &str, next: impl FnMut(&Site) -> bool) -> Done {
        let person = Presses {
            site: &self.site,
            next: std::cell::RefCell::new(next),
        };
        let cancel = CancelToken::new();
        let call = Call {
            cancel,
            person: Some(&person),
            interface: Some(&self.site),
            ..Call::default()
        };
        let start = Timestamp::from_unix_nanos(START);
        let network_clock = SimClock::new(7, start, ClockFaults::default());
        let random = Counted(AtomicU64::new(1));
        let ports = Ports {
            environment: &self.environment,
            files: &*self.files,
            clock: &self.clock,
            random: &random,
            sql_parser: &RealSqlParser::new(),
            keychain: &SimKeychain::new(),
            database: None,
            ops_database: None,
            spawner: &self.spawner,
            python: &SimPythonInstaller::new(&*self.files),
            process: &SimProcess::new(),
            network: &SimNetwork::new(7, NetworkFaults::default(), network_clock.into()),
            witness: None,
        };
        let words: Vec<String> = words.split(' ').map(str::to_owned).collect();
        let done = perform(&ports, &call, &words, &mut Hearing(&self.site));
        done.unwrap_or_else(|stopped| *stopped.0)
    }
}

/// Numbers that no two draws share.
struct Counted(AtomicU64);

impl Random for Counted {
    fn next_u64(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst)
    }

    fn fill(&self, bytes: &mut [u8]) {
        for part in bytes.chunks_mut(8) {
            let drawn = self.next_u64().to_be_bytes();
            part.copy_from_slice(&drawn[..part.len()]);
        }
    }

    fn fill_secret(&self, bytes: &mut [u8]) -> Result<(), PortError> {
        self.fill(bytes);
        Ok(())
    }
}

/// The person at the terminal, who presses Enter or Ctrl-C as the test says.
struct Presses<'a, F> {
    site: &'a Site,
    next: std::cell::RefCell<F>,
}

impl<F: FnMut(&Site) -> bool> Person for Presses<'_, F> {
    fn can_answer(&self, asked: Asked) -> bool {
        asked == Asked::Address
    }

    fn answer(&self, _: Asked, cancel: &CancelToken) -> Answer {
        if (self.next.borrow_mut())(self.site) {
            return Answer::Text(String::new());
        }
        cancel.cancel();
        Answer::Cancelled
    }
}

/// The documents that the command says.
struct Hearing<'a>(&'a Site);

impl Listener for Hearing<'_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if let Message::Outcome(Outcome::Document(document)) = message {
            self.0.0.lock().unwrap().said.push(document.value().clone());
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

/// A server that listens to nobody, and what it was told.
#[derive(Clone, Default)]
pub struct Site(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    manifest: Option<&'static [u8]>,
    port_taken: bool,
    said: Vec<Value>,
    offers: Vec<(String, String)>,
    told: Vec<LiveEvent>,
    asked: Vec<ActionRequest>,
    withdrawn: bool,
    taken: bool,
}

impl Site {
    pub fn said(&self) -> Vec<Value> {
        self.0.lock().unwrap().said.clone()
    }

    pub fn offers(&self) -> Vec<(String, String)> {
        self.0.lock().unwrap().offers.clone()
    }

    pub fn withdrawn(&self) -> bool {
        self.0.lock().unwrap().withdrawn
    }

    /// A browser uses the token.
    pub fn take(&self) {
        self.0.lock().unwrap().taken = true;
    }

    /// Another program takes the port.
    pub fn take_port(&self) {
        self.0.lock().unwrap().port_taken = true;
    }

    pub fn hold(&self, manifest: &'static [u8]) {
        self.0.lock().unwrap().manifest = Some(manifest);
    }

    /// A page asks for `request`.
    pub fn ask(&self, request: ActionRequest) {
        self.0.lock().unwrap().asked.push(request);
    }

    /// The data of each event told with the name `name`.
    pub fn told(&self, name: &str) -> Vec<Value> {
        let known = self.0.lock().unwrap();
        let named = known.told.iter().filter(|event| event.name == name);
        named
            .map(|event| serde_json::from_str(&event.data).unwrap())
            .collect()
    }
}

impl Interface for Site {
    fn manifest(&self) -> Option<&[u8]> {
        self.0.lock().unwrap().manifest
    }

    fn listen(&self, _: Option<u16>, _: &str) -> Result<Box<dyn Listening>, ListenError> {
        if self.0.lock().unwrap().port_taken {
            return Err(ListenError::InUse);
        }
        Ok(Box::new(self.clone()))
    }
}

impl Listening for Site {
    fn address(&self) -> String {
        "http://127.0.0.1:4173/".to_owned()
    }

    fn offer(&self, offer: Offer) {
        let mut known = self.0.lock().unwrap();
        known.taken = false;
        known.offers.push((offer.token, offer.session));
    }

    fn withdraw(&self) {
        self.0.lock().unwrap().withdrawn = true;
    }

    fn taken(&self) -> bool {
        self.0.lock().unwrap().taken
    }

    fn tell(&self, event: LiveEvent) {
        self.0.lock().unwrap().told.push(event);
    }

    fn asked(&self, _: Duration) -> Option<ActionRequest> {
        self.0.lock().unwrap().asked.pop()
    }

    fn served(&self) -> Vec<Served> {
        Vec::new()
    }

    fn stop(&self, _: Duration) {}
}

/// A program started, and the file it writes to.
type Started = (ProcessCommand, Option<PathBuf>);

/// Programs that end at once, each after it wrote what the test says.
pub struct Programs {
    files: Arc<SimFileSystem>,
    started: Mutex<Vec<Started>>,
    next: Mutex<(String, Option<i32>)>,
}

impl Programs {
    pub fn started(&self) -> Vec<Started> {
        self.started.lock().unwrap().clone()
    }

    /// The next program writes `output` and ends with `code`.
    pub fn next(&self, output: &str, code: Option<i32>) {
        *self.next.lock().unwrap() = (output.to_owned(), code);
    }
}

impl Spawner for Programs {
    fn spawn(&self, _: &ProcessCommand) -> Result<Box<dyn Child>, PortError> {
        panic!("the program would end with the server")
    }

    fn detach(
        &self,
        command: &ProcessCommand,
        output: Option<&Path>,
    ) -> Result<Box<dyn Child>, PortError> {
        let started = (command.clone(), output.map(Path::to_path_buf));
        self.started.lock().unwrap().push(started);
        let (text, code) = self.next.lock().unwrap().clone();
        if let Some(output) = output {
            self.files.write_new(output, text.as_bytes())?;
        }
        Ok(Box::new(Ended(code)))
    }

    fn own_id(&self) -> u32 {
        1
    }

    fn current_exe(&self) -> Result<PathBuf, PortError> {
        Ok(PathBuf::from("/usr/bin/mergus"))
    }

    fn on_termination(&self, _: CancelToken) {}
}

/// A program that ended.
struct Ended(Option<i32>);

impl Child for Ended {
    fn id(&self) -> u32 {
        2
    }

    fn take_stdout(&mut self) -> Option<Box<dyn std::io::Read + Send>> {
        None
    }

    fn try_wait(&mut self) -> Result<Option<Option<i32>>, PortError> {
        Ok(Some(self.0))
    }

    fn interrupt(&mut self) -> Result<(), PortError> {
        Ok(())
    }

    fn kill(&mut self) -> Result<(), PortError> {
        Ok(())
    }
}
