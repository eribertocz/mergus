//! `mergus ui` with a server that only remembers what it was told (MG-REQ-1430): the way in, what
//! happens in the project, and the runs that a page asks for.

mod machine;

use std::path::Path;
use std::time::Duration;

use mergus_contracts::TraceId;
use mergus_ports::FileSystem as _;
use mergus_runtime::{Action, ActionRequest, Outcome, Problem};
use serde_json::{Value, json};

use machine::{Machine, PLACE, ROOT};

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
fn mg_req_1431_7_the_browser_opens_a_private_page() {
    // A system that needs a screen has one.
    let machine = Machine::new(&[("DISPLAY", ":0")]);
    machine.ui("ui", |site| {
        let started = machine.spawner.started();
        assert_eq!(started.len(), 1);
        let (command, output) = &started[0];
        assert_eq!(*output, None);
        let token = &site.offers()[0].0;
        let shown = format!("{command:?}");
        assert!(!shown.contains(token.as_str()), "{shown}");
        let pages = machine.private("open-");
        assert_eq!(pages.len(), 1);
        assert!(command.args.last().unwrap().ends_with(&pages[0].0));
        let address = format!("url=http://127.0.0.1:4173/#{token}\"");
        assert!(pages[0].1.contains(&address), "{}", pages[0].1);
        // Once its token is used nothing leads there any more.
        site.take();
        machine.until(|| machine.private("open-").is_empty());
        false
    });
}

#[test]
fn mg_req_1431_1_a_token_is_worth_a_minute() {
    let machine = Machine::new(&[("DISPLAY", ":0")]);
    machine.ui("ui", |site| {
        machine.until(|| site.withdrawn());
        // Its address was given as soon as the clock started.
        let waited = machine.seconds();
        assert!(waited >= 59, "{waited}");
        machine.until(|| machine.private("open-").is_empty());
        false
    });
}

/// Without a screen there is no browser to open.
#[cfg(target_os = "linux")]
#[test]
fn mg_req_1430_1_without_a_browser_the_address_is_enough() {
    let machine = Machine::new(&[]);
    machine.ui("ui", |_| false);
    assert!(machine.spawner.started().is_empty());
    assert_eq!(machine.site.said().len(), 1);
}

#[test]
fn mg_req_1430_1_a_port_in_use_stops_it() {
    let machine = Machine::new(&[]);
    machine.site.take_port();
    let done = machine.ui("ui --port 4173", |_| panic!("it serves"));
    assert_eq!(done.exit_code, 1);
    assert_eq!(done.diagnostics[0].code, "MG-1401");
    assert!(done.diagnostics[0].message.contains("4173"));
}

/// What an editor does is told; what Mergus writes for itself is not (MG-REQ-1432.1).
#[test]
fn mg_req_1432_1_the_files_that_change_are_told() {
    let machine = Machine::new(&[]);
    machine.ui("ui --no-open", |site| {
        machine.write("models/daily.sql", "SELECT 2 AS id\n");
        machine.until(|| site.told("project_changed").len() == 1);
        let deleted = Path::new(ROOT).join("models/daily.sql");
        machine.files.remove_file(&deleted).unwrap();
        machine.until(|| site.told("project_changed").len() == 2);
        machine.write(".mergus/work/other.txt", "none");
        machine.write("models/orders.sql", "SELECT 30 AS id\n");
        machine.until(|| site.told("project_changed").len() == 3);
        false
    });
    let paths = |path: &str| json!({ "paths": [path] });
    let expected = ["models/daily.sql", "models/daily.sql", "models/orders.sql"].map(paths);
    assert_eq!(machine.site.told("project_changed"), expected);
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
        let journal = ".mergus/ops/journal/4bf92f3577b34da6a3ce929d0e0e4736.jsonl";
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
    let project = Path::new(ROOT).join("project.toml").display().to_string();
    let words = ["run", "--env", "dev", "--json", "--project-file", &project];
    assert_eq!(command.args, words);
    assert_eq!(command.current_dir.as_deref(), Some(Path::new(ROOT)));
    assert!(
        written
            .as_ref()
            .unwrap()
            .starts_with(Path::new(ROOT).join(PLACE))
    );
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

#[test]
fn mg_req_1409_a_run_that_does_not_start_says_why() {
    let diagnostic = json!({
        "type": "diagnostic", "severity": "error", "code": "MG-1501", "message": "too new",
        "hint": "Use it.", "location": {"file": "project.toml", "line": 2},
    });
    let (answer, _) = asked(&format!("{diagnostic}\n"), Some(1), None);
    let problem = answer.unwrap_err();
    assert_eq!(
        (problem.code.as_str(), problem.internal),
        ("MG-1501", false)
    );
    assert_eq!(problem.title, "State newer than the binary");
    assert_eq!(problem.message, "too new");
    assert_eq!(problem.location.as_deref(), Some("project.toml:2"));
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
        machine.write(&format!("{PLACE}/run-{name}.jsonl"), &text);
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
    assert!(done.diagnostics[0].message.contains("no pieces"));
}
