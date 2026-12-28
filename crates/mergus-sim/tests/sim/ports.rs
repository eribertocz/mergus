//! MG-REQ-0131: every port has a simulated implementation, deterministic for a seed.

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Clock, Database, Environment, FileSystem, HttpRequest, HttpResponse, Keychain, Message,
    Network, ObjectStore, PortError, Process, ProcessCommand, ProcessOutput, Random, SessionLimit,
    SourceConnector, Spawner, SqlParser, Timestamp,
};
use mergus_sim::{
    ClockFaults, CrashingDatabase, NetworkFaults, ObjectStoreFaults, Rate, SimChildScript,
    SimClock, SimCrash, SimEnvironment, SimFileSystem, SimKeychain, SimNetwork, SimObjectStore,
    SimProcess, SimRandom, SimSourceConnector, SimSpawner, SimSqlParser, SourceFaults,
};

/// One value of every port, as the code under simulation receives them.
struct Ports {
    clock: Arc<dyn Clock>,
    file_system: Arc<dyn FileSystem>,
    object_store: Arc<dyn ObjectStore>,
    network: Arc<dyn Network>,
    source: Arc<dyn SourceConnector>,
    random: Arc<dyn Random>,
    process: Arc<dyn Process>,
    environment: Arc<dyn Environment>,
    sql_parser: Arc<dyn SqlParser>,
    keychain: Arc<dyn Keychain>,
    spawner: Arc<SimSpawner>,
}

const SOMETIMES: Rate = Rate::per_million(300_000);

fn simulated(seed: u64) -> Ports {
    let clock = Arc::new(SimClock::new(
        seed,
        Timestamp::from_unix_nanos(1_800_000_000_000_000_000),
        ClockFaults {
            jump: SOMETIMES,
            jump_size: Duration::from_secs(3_600),
            skew_per_million: 250,
        },
    ));
    let latency = Duration::from_millis(40);
    let object_store = SimObjectStore::new(
        seed + 1,
        ObjectStoreFaults {
            error: SOMETIMES,
            latency: SOMETIMES,
            latency_duration: latency,
            partial: SOMETIMES,
            lost_write: SOMETIMES,
        },
        Arc::clone(&clock),
    );
    let network = network(seed + 2, latency, Arc::clone(&clock));
    let process = SimProcess::new();
    process.register("duckdb", output(b"v1.4.0"));
    let sql_parser = SimSqlParser::new();
    sql_parser.record("SELECT 1", r#"{"error":false,"statements":[]}"#);
    Ports {
        clock,
        file_system: Arc::new(SimFileSystem::new()),
        object_store: Arc::new(object_store),
        network: Arc::new(network),
        source: Arc::new(source(seed + 3)),
        random: Arc::new(SimRandom::new(seed + 4)),
        process: Arc::new(process),
        environment: Arc::new(
            SimEnvironment::new([("MERGUS_PROFILE", "dev")], None)
                .with_args(["validate", "--json"])
                .with_current_dir("/project"),
        ),
        sql_parser: Arc::new(sql_parser),
        keychain: Arc::new(SimKeychain::with_entries([("mergus", "token", "t0")])),
        spawner: Arc::new(SimSpawner::default()),
    }
}

fn network(seed: u64, latency: Duration, clock: Arc<SimClock>) -> SimNetwork {
    let network = SimNetwork::new(
        seed,
        NetworkFaults {
            error: SOMETIMES,
            latency: SOMETIMES,
            latency_duration: latency,
            partial: SOMETIMES,
        },
        clock,
    );
    network.route("https://api.example/items", response(b"[1,2,3,4,5,6,7,8]"));
    network.listen("db.example", 5432, Arc::new(|bytes: &[u8]| bytes.to_vec()));
    network
}

fn source(seed: u64) -> SimSourceConnector {
    let source = SimSourceConnector::new(
        seed,
        SourceFaults {
            fail: SOMETIMES,
            partial: SOMETIMES,
            change: SOMETIMES,
        },
    );
    let batches = |tag: &str| (0..4).map(|i| format!("{tag}{i}").into_bytes()).collect();
    source.register("orders", batches("v1-"), Some(batches("v2-")));
    source
}

fn response(body: &[u8]) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: Vec::new(),
        body: body.to_vec(),
    }
}

fn output(stdout: &[u8]) -> ProcessOutput {
    ProcessOutput {
        code: Some(0),
        stdout: stdout.to_vec(),
        stderr: Vec::new(),
    }
}

/// Sends one HTTP request and one TCP exchange.
fn network_round(
    network: &dyn Network,
) -> (Result<HttpResponse, PortError>, Result<Vec<u8>, PortError>) {
    let request = HttpRequest {
        method: "GET".to_owned(),
        url: "https://api.example/items".to_owned(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let tcp = network
        .tcp_connect("db.example", 5432)
        .and_then(|mut connection| {
            connection.send(b"ping-pong")?;
            connection.receive(64)
        });
    (network.http(&request), tcp)
}

/// Writes, reads and deletes keychain entries, and records what each call returned.
fn keychain_round(keychain: &dyn Keychain, round: u32) -> String {
    let account = format!("account_{}", round % 4);
    let stored = keychain.set("mergus", &account, &round.to_string());
    format!(
        "{stored:?} {:?} {:?} {:?}",
        keychain.get("mergus", &account),
        keychain.get("mergus", "token"),
        keychain.delete("mergus", "account_0"),
    )
}

/// Starts one child that writes a line and ends, and records what it wrote and returned.
fn spawn_round(spawner: &SimSpawner, round: u32) -> String {
    spawner.push(SimChildScript {
        stdout: format!("line {round}\n"),
        code: Some(i32::try_from(round % 3).unwrap_or_default()),
        ..SimChildScript::default()
    });
    let command = ProcessCommand {
        program: "mergus".to_owned(),
        ..ProcessCommand::default()
    };
    let ended = spawner.spawn(&command).and_then(|mut child| {
        let mut text = String::new();
        if let Some(mut stdout) = child.take_stdout() {
            std::io::Read::read_to_string(&mut stdout, &mut text)
                .map_err(|error| PortError::Failed(Message::said(error)))?;
        }
        Ok((child.id(), text, child.try_wait()?))
    });
    format!("{ended:?} {} {:?}", spawner.own_id(), spawner.current_exe())
}

/// Uses every port many times and records what each call returned.
fn trace(ports: &Ports) -> Result<String, PortError> {
    let mut trace = String::new();
    let dir = Path::new("/project");
    ports.file_system.create_dir_all(dir)?;
    for round in 0..50_u32 {
        let file = dir.join(format!("{}.txt", round % 3));
        let write = ports.file_system.write(&file, &round.to_le_bytes());
        let read = ports.file_system.read(&file);
        let key = format!("data/{}", round % 5);
        let put = ports.object_store.put(&key, b"0123456789");
        let get = ports.object_store.get(&key);
        let list = ports.object_store.list("data/");
        let (http, tcp) = network_round(ports.network.as_ref());
        let mut batches = Vec::new();
        if let Ok(mut reader) = ports.source.open("orders") {
            while let Ok(Some(batch)) = reader.next_batch() {
                assert!(batches.len() < 10, "the source does not end");
                batches.push(batch);
            }
        }
        ports.clock.sleep(Duration::from_millis(10));
        let mut bytes = [0_u8; 5];
        ports.random.fill(&mut bytes);
        let command = ProcessCommand {
            program: "duckdb".to_owned(),
            ..ProcessCommand::default()
        };
        let keychain = keychain_round(ports.keychain.as_ref(), round);
        let spawned = spawn_round(&ports.spawner, round);
        trace.push_str(&format!(
            "{write:?} {read:?} {put:?} {get:?} {list:?} {http:?} {tcp:?} {batches:?} {keychain:?} \
             {spawned} \
             {:?} {:?} {:?} {bytes:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}\n",
            ports.clock.now(),
            ports.clock.monotonic(),
            ports.random.next_u64(),
            ports.process.run(&command),
            ports.environment.var("MERGUS_PROFILE"),
            ports.environment.args(),
            ports.environment.current_dir(),
            ports.file_system.list_dir(dir),
            ports.sql_parser.parse("SELECT 1"),
            ports.sql_parser.parse("SELECT 2"),
        ));
    }
    Ok(trace)
}

#[test]
fn mg_req_0131_every_port_is_simulated() {
    let first = trace(&simulated(42)).unwrap();
    assert_eq!(
        first,
        trace(&simulated(42)).unwrap(),
        "same seed, same results"
    );
    assert_ne!(
        first,
        trace(&simulated(43)).unwrap(),
        "another seed, other results"
    );
    assert!(first.contains("simulated object-store error"), "{first}");
    assert!(first.contains("simulated network error"), "{first}");
    assert!(first.contains("\"line 7\\n\""), "{first}");
}

/// A process that can crash shares the machine as another does (MG-REQ-0716).
#[test]
fn mg_req_0716_a_crashing_database_has_the_limits_of_its_own() {
    let real = Arc::new(RealDatabase::new(Path::new("cache")));
    let inner: Arc<dyn Database> = real.clone();
    let database = CrashingDatabase::new(inner, Arc::new(SimCrash::never()));
    let resources = real.resources().unwrap();
    assert!(resources.is_some());
    assert_eq!(database.resources().unwrap(), resources);
    assert_eq!(database.session_limit(), None);
    let limit = SessionLimit {
        memory: 1 << 28,
        threads: NonZeroU32::MIN,
    };
    let limited = database.limited_to(limit).unwrap();
    assert_eq!(limited.session_limit(), Some(limit));
}

/// MG-REQ-1067: the names of the variables of an environment, sorted.
#[test]
fn mg_req_1067_an_environment_names_its_variables() {
    let environment = SimEnvironment::new([("PATH", "/bin"), ("HOME", "/home/ana")], None);
    assert_eq!(environment.names(), ["HOME", "PATH"]);
}

#[test]
fn mg_req_1319_1_an_environment_has_the_display_language_it_is_given() {
    let environment = SimEnvironment::new([("HOME", "/home/ana")], None);
    assert_eq!(environment.display_language(), None);
    let environment = environment.with_display_language("es-PE");
    assert_eq!(environment.display_language().as_deref(), Some("es-PE"));
    assert_eq!(environment.names(), ["HOME"]);
}

#[test]
fn mg_req_0688_5_a_machine_that_cannot_confine_a_child_says_so() {
    let process = SimProcess::new();
    assert_eq!(process.confinement(), Ok(()));
    process.cannot_confine("no Landlock");
    let refused = process.confinement().unwrap_err();
    assert!(matches!(refused, PortError::Unconfined(_)), "{refused}");
}

#[test]
fn mg_req_0131_a_store_lists_the_keys_under_a_prefix() {
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let store = SimObjectStore::new(1, ObjectStoreFaults::default(), Arc::new(clock));
    for key in ["a/1", "a/2", "b/1"] {
        store.put(key, b"x").unwrap();
    }
    assert_eq!(store.list("a/").unwrap(), ["a/1", "a/2"]);
}
