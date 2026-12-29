//! `mergus ui` with a server that only remembers what it was told (MG-REQ-1430): the way in, what
//! happens in the project, and the runs that a page asks for.

mod door;
mod incidents;
mod machine;
mod programs;

use std::path::Path;
use std::time::Duration;

use mergus_contracts::TraceId;
use mergus_ports::FileSystem as _;
use mergus_runtime::{Action, ActionRequest, Offer, Outcome, Problem, Served};
use serde_json::{Value, json};

use machine::{Machine, ROOT, place, work};

#[test]
fn mg_req_1430_5_the_address_is_said_as_soon_as_it_listens() {
    let machine = Machine::new(&[]);
    let mut seen = 0;
    let done = machine.ui("ui --port 4173 --no-open", |site| {
        // The command goes on, and its document was already said.
        seen = site.said().len();
        false
    });
    assert_eq!((done.exit_code, seen), (0, 1));
    let said = machine.site.said();
    let address = said[0]["address"].as_str().unwrap();
    let expected = json!({"contract": "mergus_ui", "contract_version": 1, "address": address});
    assert_eq!(said[0], expected);
    let token = address.strip_prefix("http://127.0.0.1:4173/#").unwrap();
    // 256 bits, and another 256 for the session it opens.
    assert!(token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let (offered, session) = machine.site.offers()[0].clone();
    assert_eq!(offered, token);
    assert!(session.len() == 64 && session != token);
    assert!(machine.spawner.started().is_empty(), "a browser was opened");
    // The person is told what the address is worth, and how to stop.
    let noted = machine.site.noted();
    assert_eq!(noted.len(), 1, "{noted:?}");
    assert!(noted[0].contains("as you") && noted[0].contains("Ctrl-C"));
}

/// Neither secret goes to a log by mistake.
#[test]
fn mg_req_1431_6_an_offer_shows_no_secret() {
    let (token, session) = ("the-token".to_owned(), "the-session".to_owned());
    assert_eq!(format!("{:?}", Offer { token, session }), "Offer { .. }");
}

#[test]
fn mg_req_1431_1_enter_gives_another_address() {
    let machine = Machine::new(&[]);
    let mut presses = 0;
    machine.ui("ui --no-open", |_| {
        presses += 1;
        presses < 3
    });
    let said = machine.site.said();
    assert_eq!(said.len(), 3, "{said:?}");
    assert_ne!(said[0]["address"], said[1]["address"]);
    let offers = machine.site.offers();
    let last = said[2]["address"].as_str().unwrap();
    assert!(last.ends_with(&offers[2].0));
}

#[test]
fn mg_req_1430_1_a_port_in_use_stops_it() {
    let machine = Machine::new(&[]);
    machine.site.take_port();
    let done = machine.ui("ui --port 4173", |_| panic!("it serves"));
    assert_eq!(done.exit_code, 1);
    assert_eq!(done.diagnostics[0].code, "MG-1401");
    assert!(done.diagnostics[0].message.to_string().contains("4173"));
}

/// What an editor does is told; what Mergus writes for itself is not (MG-REQ-1432.1).
#[test]
fn mg_req_1432_1_the_files_that_change_are_told() {
    let machine = Machine::new(&[]);
    machine.ui("ui --no-open", |site| {
        machine.write("code/models/daily.sql", "SELECT 2 AS id\n");
        machine.until(|| site.told("project_changed").len() == 1);
        let deleted = Path::new(ROOT).join("code/models/daily.sql");
        machine.files.remove_file(&deleted).unwrap();
        machine.until(|| site.told("project_changed").len() == 2);
        machine.write(work("other.txt"), "none");
        machine.write("code/models/orders.sql", "SELECT 30 AS id\n");
        machine.until(|| site.told("project_changed").len() == 3);
        false
    });
    let paths = |path: &str| json!({ "paths": [path] });
    let expected = [
        "code/models/daily.sql",
        "code/models/daily.sql",
        "code/models/orders.sql",
    ]
    .map(paths);
    assert_eq!(machine.site.told("project_changed"), expected);
}

/// The work folder of the project is where its `code/project.toml` says, whenever it changes.
#[test]
fn mg_req_1432_1_the_runs_are_followed_where_the_project_says() {
    let machine = Machine::new(&[]);
    let path = Path::new(ROOT).join("code/project.toml");
    let before = String::from_utf8(machine.files.read(&path).unwrap()).unwrap();
    machine.ui("ui --no-open", |site| {
        // Another setting moves nothing.
        machine.write("code/project.toml", &format!("{before}\n"));
        machine.until(|| site.told("project_changed").len() == 1);
        assert!(site.told("resync").is_empty());
        let cache = "[cache]\nlocation = \"there\"\n";
        machine.write("code/project.toml", &format!("{before}\n{cache}"));
        machine.until(|| site.told("project_changed").len() == 2);
        assert_eq!(site.told("resync"), [json!({})]);
        let event = json!({ "kind": "event", "data": { "type": "run_started" } });
        let there = mergus_project::work_folder(&Path::new(ROOT).join("there"), Path::new(ROOT));
        machine.write(there.join("journal/a.jsonl"), &format!("{event}\n"));
        machine.until(|| !site.told("mergus_events").is_empty());
        false
    });
}

/// The events of a run are told as they were journaled, and the pointer it moved.
#[test]
fn mg_req_1432_1_the_events_of_a_run_are_told() {
    let machine = Machine::new(&[]);
    let event = json!({
        "contract": "mergus_events", "contract_version": 1, "type": "published",
        "run_id": "4bf92f3577b34da6a3ce929d0e0e4736", "sequence": 3,
        "timestamp": "2026-11-22T23:15:14.000Z", "environment": "dev", "manifest_id": "abc",
    });
    let line = format!("{}\n", json!({ "kind": "event", "data": event }));
    machine.ui("ui --no-open", |site| {
        let journal = work("journal/4bf92f3577b34da6a3ce929d0e0e4736.jsonl");
        machine.write(journal, &line);
        machine.until(|| !site.told("published").is_empty());
        false
    });
    assert_eq!(machine.site.told("mergus_events"), [event]);
    let moved = json!({ "environment": "dev", "manifest_id": "abc" });
    assert_eq!(machine.site.told("published"), [moved]);
}

const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";

/// Asks for a run whose process writes `output` and ends with `code`; what the page is
/// answered, and whether the file with the output is still there.
fn asked(
    output: &str,
    code: Option<i32>,
    trace: Option<TraceId>,
) -> (Result<String, Problem>, bool) {
    let machine = Machine::new(&[]);
    let mut answered = None;
    let mut kept = false;
    machine.ui("ui --no-open --env dev", |site| {
        machine.spawner.next(output, code);
        let (sender, receiver) = std::sync::mpsc::channel();
        site.ask(ActionRequest {
            action: Action::Run,
            trace: trace.clone(),
            answer: Box::new(move |answer| sender.send(answer).unwrap()),
        });
        answered = Some(receiver.recv_timeout(Duration::from_secs(20)).unwrap());
        if code == Some(0) {
            machine.until(|| machine.private("run-").is_empty());
        }
        false
    });
    let started = machine.spawner.started();
    let (command, written) = &started[0];
    let project = Path::new(ROOT).display().to_string();
    let words = ["run", "--env", "dev", "--json", "--project", &project];
    assert_eq!(command.args, words);
    assert_eq!(command.current_dir.as_deref(), Some(Path::new(ROOT)));
    assert!(written.as_ref().unwrap().starts_with(place()));
    let given = &command.env[0];
    assert_eq!(given.0, "TRACEPARENT");
    assert_eq!(TraceId::parse(&given.1), trace);
    kept |= !machine.private("run-").is_empty();
    (answered.unwrap(), kept)
}

#[test]
fn mg_req_1430_4_a_run_is_a_process_with_a_private_output() {
    let trace = TraceId::parse(&format!("00-{TRACE}-b7ad6b7169203331-01"));
    let started = "{\"type\":\"run_started\",\"run_id\":\"the-run\"}\n";
    for trace in [trace, None] {
        let (answer, kept) = asked(started, Some(0), trace);
        assert_eq!(answer.unwrap(), "the-run");
        assert!(!kept, "its output is kept after a good end");
    }
    // One that Mergus itself broke is kept, for a report.
    let (answer, kept) = asked(started, Some(10), None);
    assert_eq!(answer.unwrap(), "the-run");
    assert!(kept);
}

/// The page waits for the first event of the run, for a minute.
#[test]
fn mg_req_1409_a_page_waits_for_its_run_to_start() {
    let machine = Machine::new(&[]);
    let warning = json!({ "type": "diagnostic", "severity": "warning", "code": "MG-0101" });
    let started = json!({ "type": "run_started", "run_id": "the-run" });
    machine.ui("ui --no-open", |site| {
        machine.spawner.go_on();
        let ask = || {
            let (sender, receiver) = std::sync::mpsc::channel();
            let answer = Box::new(move |answer| sender.send(answer).unwrap());
            let (action, trace) = (Action::Run, None);
            site.ask(ActionRequest {
                action,
                trace,
                answer,
            });
            // It starts before any time passes.
            machine.pass(0);
            machine.pass(59);
            assert!(
                receiver.try_recv().is_err(),
                "it answered before the run started"
            );
            receiver
        };
        let answered = ask();
        let output = machine.private("run-").remove(0).0;
        machine.write(place().join(output), &format!("{warning}\n{started}\n"));
        let answer = answered.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(answer.unwrap(), "the-run");
        let answered = ask();
        machine.pass(1);
        assert!(
            answered
                .recv_timeout(Duration::from_secs(20))
                .unwrap()
                .is_err()
        );
        false
    });
}

#[test]
fn mg_req_1409_a_run_that_does_not_start_says_why() {
    let diagnostic = json!({
        "type": "diagnostic", "severity": "error", "code": "MG-1501", "message": "too new",
        "hint": "Use it.", "location": {"file": "code/project.toml", "line": 2},
    });
    let (answer, _) = asked(&format!("{diagnostic}\n"), Some(1), None);
    let problem = answer.unwrap_err();
    assert_eq!(
        (problem.code.as_str(), problem.internal),
        ("MG-1501", false)
    );
    assert_eq!(problem.title, "State newer than the binary");
    assert_eq!(problem.message, "too new");
    assert_eq!(problem.location.as_deref(), Some("code/project.toml:2"));
    let (answer, _) = asked("not an event\n", None, None);
    let problem = answer.unwrap_err();
    assert_eq!((problem.code.as_str(), problem.internal), ("MG-1304", true));
}

/// The output of the runs that ended while no server was there goes with the next one.
#[test]
fn mg_req_1430_4_the_next_server_removes_what_is_left() {
    let machine = Machine::new(&[]);
    // The first one marks the state of the project as that of this version.
    machine.ui("ui --no-open", |_| false);
    for (name, code) in [
        ("good", Some(0)),
        ("failed", Some(1)),
        ("broken", Some(10)),
        ("going", None),
    ] {
        let end = code.map(|code| json!({ "type": "run_finished", "exit_code": code }));
        let text = end.map_or_else(|| "{}\n".to_owned(), |end| format!("{{}}\n{end}\n"));
        machine.write(place().join(format!("run-{name}.jsonl")), &text);
    }
    let done = machine.ui("ui --no-open", |_| false);
    assert_eq!(done.exit_code, 0, "{:?}", done.diagnostics);
    let left: Vec<String> = machine
        .private("run-")
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(left, ["run-broken.jsonl", "run-going.jsonl"]);
}

#[test]
fn mg_req_1440_the_manifest_has_the_address_of_its_host() {
    let machine = Machine::new(&[]);
    let words = "ui --manifest --base https://mergus.example.com/api";
    machine
        .site
        .hold(b"{\"module\":\"mergus\",\"backend\":{\"base\":\"\",\"paths\":[\"/graph\"]}}");
    let done = machine.ui(words, |_| panic!("it serves"));
    let Some(Outcome::Pieces(manifest)) = done.outcome else {
        panic!("{:?}", done.diagnostics)
    };
    let expected: Value = json!({
        "module": "mergus",
        "backend": {"base": "https://mergus.example.com/api", "paths": ["/graph"]},
    });
    assert_eq!(manifest, expected);
    assert!(machine.site.offers().is_empty());

    // A program built without the interface says so.
    let machine = Machine::new(&[]);
    let done = machine.ui(words, |_| panic!("it serves"));
    assert_eq!(done.exit_code, 1);
    assert!(
        done.diagnostics[0]
            .message
            .to_string()
            .contains("no pieces")
    );
}

/// The trace of who starts Mergus is in what the command says, as a CI job reads it.
#[test]
fn mg_req_1458_1_a_command_says_the_trace_of_its_caller() {
    let header = format!("00-{TRACE}-b7ad6b7169203331-01");
    let machine = Machine::new(&[("TRACEPARENT", &header)]);
    machine.write("code/models/broken.sql", "SELEC 1\n");
    let done = machine.ui("validate", |_| panic!("it serves"));
    assert_eq!(done.exit_code, 1);
    let events = machine.site.events();
    assert!(!events.is_empty());
    assert!(
        events.iter().all(|event| event["trace_id"] == TRACE),
        "{events:?}"
    );
}

#[test]
fn mg_req_1458_1_each_request_is_one_log_line() {
    let machine = Machine::new(&[]);
    let trace = TraceId::parse(&format!("00-{TRACE}-b7ad6b7169203331-01"));
    machine.ui("ui --no-open", |site| {
        for trace in [trace.clone(), None] {
            site.serve(Served {
                method: "GET",
                route: "unknown",
                status: 404,
                took: Duration::from_millis(3),
                trace,
            });
        }
        false
    });
    let logged = machine.site.logged();
    assert_eq!(logged.len(), 2, "{logged:?}");
    for (line, trace) in logged.iter().zip([json!(TRACE), Value::Null]) {
        assert_eq!(
            (&line["level"], &line["event"]),
            (&json!("info"), &json!("request"))
        );
        assert_eq!(line["trace_id"], trace);
        let fields = json!({
            "method": "GET", "route": "unknown", "status": 404, "duration_ms": 3,
        });
        assert_eq!(line["fields"], fields);
    }
}
