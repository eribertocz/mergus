//! A machine with a small project, whose clock is simulated, whose programs write what the test
//! says, and whose server only remembers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mergus_ports::real::{RealClock, RealSqlParser};
use mergus_ports::{Clock, FileSystem as _, MonotonicTime, PortError, Random, Timestamp};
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

use super::incidents::Incidents;
use super::programs::Programs;

/// The root of the project.
pub const ROOT: &str = "/work/shop";

/// The private files of the servers of a project.
pub fn place() -> PathBuf {
    work("ui")
}

/// The place `part` has in the work folder of the project (MG-REQ-0540.1).
pub fn work(part: &str) -> PathBuf {
    let cache = Path::new("/home/ana/.cache").join("mergus");
    mergus_project::work_folder(&cache, Path::new(ROOT)).join(part)
}

/// 2026-11-22T23:15:14Z, when the machine starts.
pub const START: i128 = 1_795_389_314_000_000_000;

/// How long a test may last, on the clock of this computer: far longer than any of them does.
const LONGEST: Duration = Duration::from_secs(10);

/// Fails in the thread that calls it when the test that started with `start` lasts too long. What
/// each thread of the command waits with calls it, so that none waits for ever and the command
/// ends.
fn in_time(start: &RealClock) {
    let lasted = start.monotonic().elapsed();
    assert!(lasted < LONGEST, "it waits for what does not happen");
}

pub struct Machine {
    pub files: Arc<SimFileSystem>,
    pub site: Site,
    pub spawner: Programs,
    /// Operations, when there are any.
    pub incidents: Option<Incidents>,
    environment: SimEnvironment,
    clock: Still,
}

impl Machine {
    /// A machine with the variables `variables` and a project with one model and the environment
    /// `dev`.
    pub fn new(variables: &[(&str, &str)]) -> Self {
        let files = Arc::new(SimFileSystem::new());
        let start = Timestamp::from_unix_nanos(START);
        let machine = Self {
            spawner: Programs::new(Arc::clone(&files)),
            files,
            site: Site::default(),
            incidents: None,
            environment: SimEnvironment::new(variables.iter().copied(), None)
                .with_current_dir(ROOT)
                .with_cache_dir("/home/ana/.cache"),
            clock: Still(
                SimClock::new(7, start, ClockFaults::default()),
                RealClock::new(),
            ),
        };
        machine.write(
            "code/project.toml",
            "name = \"shop\"\n\n[environments.dev]\n",
        );
        machine.write(
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        );
        machine.write("code/models/orders.sql", "SELECT 1 AS id\n");
        machine
    }

    /// Writes the file `path`, from the folder of the project unless it is a whole path.
    pub fn write(&self, path: impl AsRef<Path>, text: &str) {
        let path = Path::new(ROOT).join(path);
        self.files.create_dir_all(path.parent().unwrap()).unwrap();
        self.files.write(&path, text.as_bytes()).unwrap();
    }

    /// The name and the text of each private file of the server that starts with `prefix`.
    pub fn private(&self, prefix: &str) -> Vec<(String, String)> {
        let listed = self.files.list_dir(&place()).unwrap_or_default();
        let named = listed.into_iter().filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_owned();
            // One that is removed meanwhile is not there.
            let text = String::from_utf8(self.files.read(&path).ok()?).unwrap();
            name.starts_with(prefix).then_some((name, text))
        });
        named.collect()
    }

    /// Lets `seconds` pass, and waits until the server saw it.
    pub fn pass(&self, seconds: u64) {
        self.clock.0.advance(Duration::from_secs(seconds));
        // The first look may have started before.
        let looks = self.site.looks();
        self.until(|| self.site.looks() >= looks + 2);
    }

    /// Waits for `happened`, on the clock of this computer, as other threads make it happen.
    pub fn until(&self, happened: impl Fn() -> bool) {
        while !happened() {
            self.clock.sleep(Duration::ZERO);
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
            ops_database: self.incidents.as_ref().map(|database| database as _),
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

/// A clock whose time passes only when the test says: a thread that waits looks again at once, and
/// how often it does changes nothing. The clock of this computer has the start of the test.
struct Still(SimClock, RealClock);

impl Clock for Still {
    fn now(&self) -> Timestamp {
        self.0.now()
    }

    fn monotonic(&self) -> MonotonicTime {
        self.0.monotonic()
    }

    fn sleep(&self, _: Duration) {
        in_time(&self.1);
        self.1.sleep(Duration::from_millis(1));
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
        in_time(&self.site.1);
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
        let mut known = self.0.0.lock().unwrap();
        match message {
            Message::Outcome(Outcome::Document(document)) => {
                known.said.push(document.value().clone());
            }
            Message::Event(event) => known.events.push(event.value().clone()),
            Message::Note(line) => known.noted.push(line.to_string()),
            Message::Log(line) => known.logged.push(serde_json::from_str(line).unwrap()),
            _ => {}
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

/// A server that listens to nobody, what it was told, and the start of the test.
#[derive(Clone, Default)]
pub struct Site(Arc<Mutex<Known>>, RealClock);

#[derive(Default)]
struct Known {
    manifest: Option<&'static [u8]>,
    port_taken: bool,
    said: Vec<Value>,
    events: Vec<Value>,
    logged: Vec<Value>,
    noted: Vec<String>,
    served: Vec<Served>,
    offers: Vec<(String, String)>,
    told: Vec<LiveEvent>,
    asked: Vec<ActionRequest>,
    /// How often the command asked for the next request.
    looks: u32,
    withdrawn: bool,
    taken: bool,
}

impl Site {
    pub fn said(&self) -> Vec<Value> {
        self.0.lock().unwrap().said.clone()
    }

    /// What the command said beside its documents.
    pub fn noted(&self) -> Vec<String> {
        self.0.lock().unwrap().noted.clone()
    }

    /// The events of the command.
    pub fn events(&self) -> Vec<Value> {
        self.0.lock().unwrap().events.clone()
    }

    /// The log lines of the command.
    pub fn logged(&self) -> Vec<Value> {
        self.0.lock().unwrap().logged.clone()
    }

    /// A request was answered.
    pub fn serve(&self, served: Served) {
        self.0.lock().unwrap().served.push(served);
    }

    pub fn offers(&self) -> Vec<(String, String)> {
        self.0.lock().unwrap().offers.clone()
    }

    fn looks(&self) -> u32 {
        self.0.lock().unwrap().looks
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
        // Another thread gets its turn.
        in_time(&self.1);
        self.1.sleep(Duration::from_millis(1));
        let mut known = self.0.lock().unwrap();
        known.looks += 1;
        known.asked.pop()
    }

    fn served(&self) -> Vec<Served> {
        std::mem::take(&mut self.0.lock().unwrap().served)
    }

    fn stop(&self, _: Duration) {}
}
