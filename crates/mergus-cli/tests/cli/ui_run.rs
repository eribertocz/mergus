//! `mergus ui` with the real binary: a browser of a test opens the address it prints, and a run
//! that it asks for is a run like any other (MG-REQ-1430, MG-REQ-1409, MG-REQ-1458).

use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_ports::real::{RealClock, RealDatabase, RealFileSystem, RealNetwork, RealSpawner};
use mergus_ports::{
    Child, Clock as _, Database as _, DatabaseLocation, FileSystem as _, HttpRequest, HttpResponse,
    Network as _, ProcessCommand, Spawner as _,
};
use serde_json::Value;

use crate::support::{mergus, write};

const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";

/// A project with one model and no zone: its runs publish nothing and need no extension.
#[cfg(test)]
fn project(name: &str) -> PathBuf {
    let name = format!("mergus-cli-{name}");
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &name).join("project");
    write(&root.join("project.toml"), "name = \"shop\"\n");
    write(&root.join("models").join("orders.sql"), "SELECT 1 AS id\n");
    root
}

/// Waits until `found` gives something.
#[cfg(test)]
fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let clock = RealClock::new();
    let start = clock.monotonic().elapsed();
    loop {
        if let Some(found) = found() {
            return found;
        }
        let waited = clock.monotonic().elapsed().saturating_sub(start);
        assert!(waited < Duration::from_secs(60), "no {what}");
        clock.sleep(Duration::from_millis(50));
    }
}

/// The JSON lines of the file at `path`; none when it is not there.
#[cfg(test)]
fn lines(path: &Path) -> Vec<Value> {
    let bytes = RealFileSystem.read(path).unwrap_or_default();
    let text = String::from_utf8(bytes).unwrap();
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// A server that runs, and the browser that opened its address.
struct Ui {
    child: Box<dyn Child>,
    /// What it writes, on standard output and standard error.
    output: PathBuf,
    /// Its address, without the token.
    address: String,
    cookie: String,
}

#[cfg(test)]
impl Ui {
    /// Starts `mergus ui --json --no-open` with `args` in `root` and opens its address.
    fn start(root: &Path, args: &[&str]) -> Self {
        let output = root.with_file_name(format!("ui-{}.jsonl", args.len()));
        let all = ["ui", "--json", "--no-open"].iter().chain(args);
        let command = ProcessCommand {
            program: env!("CARGO_BIN_EXE_mergus").to_owned(),
            args: all.map(|arg| (*arg).to_owned()).collect(),
            current_dir: Some(root.to_path_buf()),
            ..ProcessCommand::default()
        };
        let child = RealSpawner.detach(&command, Some(&output)).unwrap();
        let document = until("address", || lines(&output).into_iter().next());
        assert_eq!(document["contract"], "mergus_ui", "{document}");
        let full = document["address"].as_str().unwrap();
        let (address, token) = full.split_once('#').unwrap();
        let mut ui = Self {
            child,
            output,
            address: address.to_owned(),
            cookie: String::new(),
        };
        let body = format!("{{\"token\":\"{token}\"}}");
        let answer = ui.post("api/v1/session", &[], &body);
        assert_eq!(answer.status, 204);
        let set = header(&answer, "set-cookie").unwrap();
        ui.cookie = set.split(';').next().unwrap().to_owned();
        ui
    }

    fn ask(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> HttpResponse {
        let cookie = ("Cookie", self.cookie.as_str());
        let headers = headers.iter().chain([&cookie]);
        let request = HttpRequest {
            method: method.to_owned(),
            url: format!("{}{path}", self.address),
            headers: headers
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            body: body.as_bytes().to_vec(),
        };
        RealNetwork::new().http(&request).unwrap()
    }

    fn post(&self, path: &str, headers: &[(&str, &str)], body: &str) -> HttpResponse {
        let own = [
            ("X-Mergus-Request", "1"),
            ("Content-Type", "application/json"),
        ];
        self.ask("POST", path, &[&own, headers].concat(), body)
    }

    /// Asks for a run and gives its `run_id`.
    fn run(&self, headers: &[(&str, &str)]) -> String {
        let answer = self.post("api/v1/actions/run", headers, "{}");
        let text = String::from_utf8(answer.body).unwrap();
        assert_eq!(answer.status, 202, "{text}");
        let body: Value = serde_json::from_str(&text).unwrap();
        body["run_id"].as_str().unwrap().to_owned()
    }

    /// Presses Ctrl-C and checks that it ends well. On Windows a program cannot press it for
    /// another, which is ended at once.
    fn interrupt(mut self) {
        self.child.interrupt().unwrap();
        let code = until("end", || self.child.try_wait().unwrap());
        if cfg!(unix) {
            assert_eq!(code, Some(0));
        }
    }
}

/// The value of the header `name`.
#[cfg(test)]
fn header<'a>(answer: &'a HttpResponse, name: &str) -> Option<&'a str> {
    let mut headers = answer.headers.iter();
    let found = headers.find(|(known, _)| known.eq_ignore_ascii_case(name))?;
    Some(&found.1)
}

/// The entry of `run_id` in the audit log of the project at `root`, once it ended.
#[cfg(test)]
fn audited(root: &Path, run_id: &str) -> Value {
    let log = root.join(".mergus").join("ops").join("audit.jsonl");
    until("audit entry", || {
        lines(&log)
            .into_iter()
            .find(|entry| entry["run_id"] == run_id)
    })
}

#[test]
fn mg_req_1430_ui_command_serves_the_project() {
    let root = project("ui-serves");
    // It starts with a project that has errors (MG-REQ-1430.2).
    write(&root.join("models").join("broken.sql"), "SELEC 1\n");
    let ui = Ui::start(&root, &[]);
    assert!(
        ui.address.starts_with("http://127.0.0.1:"),
        "{}",
        ui.address
    );
    let page = ui.ask("GET", "", &[], "");
    assert_eq!(page.status, 200);
    let kind = header(&page, "content-type");
    assert_eq!(kind, Some("text/html; charset=utf-8"));

    // It has no lock: a command and another server work on the project at the same time, and
    // only the port is of one of them (MG-REQ-1430.3).
    let (events, code, _) = mergus(&root, &["validate", "--json"]);
    assert_eq!(code, Some(1), "{events:?}");
    let port = ui.address.trim_end_matches('/').rsplit(':').next().unwrap();
    let (events, code, _) = mergus(&root, &["ui", "--json", "--no-open", "--port", port]);
    assert_eq!(code, Some(1), "{events:?}");
    assert!(
        events.iter().any(|event| event["code"] == "MG-1401"),
        "{events:?}"
    );
    let other = Ui::start(&root, &["--env", "prod"]);
    assert_ne!(other.address, ui.address);
    // The session of one is not a session of the other.
    let crossed = Ui {
        cookie: ui.cookie.clone(),
        ..other
    };
    assert_eq!(crossed.ask("GET", "api/v1/events/x", &[], "").status, 401);
    crossed.interrupt();

    // An error of the project is that of the command.
    let refused = ui.post("api/v1/actions/run", &[], "{}");
    RealFileSystem
        .remove_file(&root.join("models").join("broken.sql"))
        .unwrap();
    assert!([202, 409].contains(&refused.status), "{}", refused.status);

    // A run goes on when the server that started it ends (MG-REQ-1430.4).
    let run = ui.run(&[]);
    ui.interrupt();
    assert_eq!(audited(&root, &run)["exit_code"], 0);

    // Outside a project it stops as every command does.
    let outside = root.with_file_name("outside");
    RealFileSystem.create_dir_all(&outside).unwrap();
    let (events, code, _) = mergus(&outside, &["ui", "--json", "--no-open"]);
    assert_eq!(code, Some(1));
    assert!(
        events.iter().any(|event| event["code"] == "MG-1302"),
        "{events:?}"
    );
}

#[test]
fn mg_req_1409_ui_action_records_signed_in_user() {
    let root = project("ui-actor");
    let ui = Ui::start(&root, &[]);
    // Whoever the page says it is, it is the person who started the server.
    let forged = ui.post("api/v1/actions/run", &[], "{\"actor\":{\"id\":\"root\"}}");
    assert_eq!(forged.status, 400);
    let run = ui.run(&[("X-Actor", "root")]);
    let from_page = audited(&root, &run);
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(0), "{events:?}");
    let in_terminal = audited(&root, events[0]["run_id"].as_str().unwrap());
    assert_eq!(from_page["actor"]["kind"], "person");
    assert_eq!(from_page["actor"], in_terminal["actor"]);
    ui.interrupt();
}

#[test]
fn mg_req_1410_no_users_or_roles_in_mergus() {
    // The CLI says it where the server is started, and has no word of a user or of a role.
    let program = env!("CARGO_BIN_EXE_mergus");
    let help = |words: &[&str]| {
        let command = ProcessCommand {
            program: program.to_owned(),
            args: words.iter().map(|word| (*word).to_owned()).collect(),
            ..ProcessCommand::default()
        };
        use mergus_ports::Process as _;
        let output = mergus_ports::real::RealProcess.run(&command).unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let ui = help(&["ui", "--help"]);
    assert!(
        ui.contains("whoever opens its address can see and do everything"),
        "{ui}"
    );
    let all = help(&["schema", "--all"]).to_lowercase();
    for word in [
        "\"--user",
        "\"--role",
        "\"user",
        "\"role",
        "\"login",
        "\"permission",
    ] {
        assert!(!all.contains(word), "{word}");
    }
    // Every session may do the same: there is nothing to give one and not another.
    let root = project("ui-roles");
    let first = Ui::start(&root, &[]);
    let answer = first.ask("GET", "api/v1/users", &[], "");
    assert_eq!(answer.status, 404);
    let run = first.run(&[]);
    audited(&root, &run);
    first.interrupt();
}

#[test]
fn mg_req_1458_a_request_is_followed_by_its_trace() {
    let root = project("ui-trace");
    let ui = Ui::start(&root, &[]);
    let header = format!("00-{TRACE}-b7ad6b7169203331-01");
    let traced = ui.run(&[("traceparent", &header)]);
    audited(&root, &traced);
    // A run with nothing to compute has nothing to log.
    write(&root.join("models").join("orders.sql"), "SELECT 2 AS id\n");
    let plain = ui.run(&[("traceparent", "00-not-a-trace-01")]);
    audited(&root, &plain);
    let output = ui.output.clone();
    ui.interrupt();

    // The log record of each request, with nothing else of its header.
    let traces: Vec<Value> = lines(&output)
        .into_iter()
        .filter(|line| line["event"] == "request")
        .filter(|line| line["fields"]["route"] == "/api/v1/actions/run")
        .map(|line| line["trace_id"].clone())
        .collect();
    assert_eq!(traces, [Value::from(TRACE), Value::Null]);
    let text = String::from_utf8(RealFileSystem.read(&output).unwrap()).unwrap();
    assert!(!text.contains("b7ad6b7169203331"), "{text}");

    // The events and the log of the run.
    for (run, trace) in [(&traced, Value::from(TRACE)), (&plain, Value::Null)] {
        let logs = root.join(".mergus").join("ops").join("logs");
        let log = lines(&logs.join(format!("{run}.jsonl")));
        assert!(!log.is_empty());
        assert!(log.iter().all(|line| line["trace_id"] == trace), "{log:?}");
    }

    // A caller of the terminal, such as a CI job, gives it in a variable.
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: ["validate", "--json"].map(str::to_owned).to_vec(),
        current_dir: Some(root.clone()),
        env: vec![("TRACEPARENT".to_owned(), header)],
        clear_env: false,
    };
    use mergus_ports::Process as _;
    let output = mergus_ports::real::RealProcess.run(&command).unwrap();
    for line in String::from_utf8(output.stdout).unwrap().lines() {
        let event: Value = serde_json::from_str(line).unwrap();
        assert_eq!(event["trace_id"], TRACE, "{line}");
    }
}

/// A run that ends while another process reads the ops database, as the server does, waits for
/// it and loses nothing (MG-REQ-1430.3).
#[test]
fn mg_req_1430_3_a_run_ends_while_the_server_reads() {
    let root = project("ui-reads");
    let (_, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(0));
    let ops = root.join(".mergus").join("ops").join("ops.duckdb");
    let database = RealDatabase::new(&root.with_file_name("cache"));
    let reader = database.connect(&DatabaseLocation::ReadOnly(ops)).unwrap();
    let (events, code, stderr) = std::thread::scope(|scope| {
        let run = scope.spawn(|| mergus(&root, &["run", "--json"]));
        RealClock::new().sleep(Duration::from_secs(3));
        assert!(!run.is_finished(), "it did not wait");
        drop(reader);
        run.join().unwrap()
    });
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        events.iter().all(|event| event["type"] != "diagnostic"),
        "{events:?}"
    );
    let journals = root.join(".mergus").join("ops").join("journal");
    let left = RealFileSystem.list_dir(&journals).unwrap_or_default();
    assert!(
        !left
            .iter()
            .any(|path| path.extension().is_some_and(|it| it == "jsonl")),
        "{left:?}"
    );
}

/// The events of a run in a terminal reach the page as they are written (MG-REQ-1432.1).
#[test]
fn mg_req_1432_1_a_page_sees_a_run_of_the_terminal() {
    let root = project("ui-live");
    let ui = Ui::start(&root, &[]);
    let host = ui
        .address
        .trim_start_matches("http://")
        .trim_end_matches('/');
    let port = host.rsplit(':').next().unwrap().parse().unwrap();
    let mut page = RealNetwork::new().tcp_connect("127.0.0.1", port).unwrap();
    let cookie = &ui.cookie;
    let request =
        format!("GET /api/v1/events HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\n\r\n");
    page.send(request.as_bytes()).unwrap();
    let mut text = String::new();
    let mut read = |wanted: &str, text: &mut String| {
        while !text.contains(wanted) {
            let part = page.receive(1 << 16).unwrap();
            assert!(!part.is_empty(), "{text}");
            text.push_str(&String::from_utf8_lossy(&part));
        }
    };
    read(": open", &mut text);
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(0));
    read("\"type\":\"run_finished\"", &mut text);
    for event in &events {
        assert!(
            text.contains(&event.to_string()),
            "{event} is not in {text}"
        );
    }
    ui.interrupt();
}

/// A person reads the address, also with `--quiet`, and what it gives to whoever opens it
/// (MG-REQ-1430.5, MG-REQ-1410).
#[test]
fn mg_req_1430_5_a_person_reads_the_address() {
    let root = project("ui-person");
    let shown = |name: &str, args: &[&str], wanted: &str| {
        let output = root.with_file_name(name);
        let command = ProcessCommand {
            program: env!("CARGO_BIN_EXE_mergus").to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            current_dir: Some(root.clone()),
            ..ProcessCommand::default()
        };
        let mut child = RealSpawner.detach(&command, Some(&output)).unwrap();
        let text = until(wanted, || {
            let text = String::from_utf8(RealFileSystem.read(&output).unwrap()).unwrap();
            text.contains(wanted).then_some(text)
        });
        child.interrupt().unwrap();
        until("end", || child.try_wait().unwrap());
        text
    };
    let quiet = shown("quiet.txt", &["ui", "--no-open", "--quiet"], "/#");
    assert!(quiet.starts_with("http://127.0.0.1:"), "{quiet}");
    assert_eq!(quiet.lines().count(), 1, "{quiet}");
    let whole = shown("whole.txt", &["ui", "--no-open"], "Ctrl-C to stop");
    assert!(
        whole.contains("can see and do everything here, as you"),
        "{whole}"
    );
}
