//! What a page asks to do (MG-REQ-1409, MG-REQ-1458), and the end of the server while it waits
//! (MG-REQ-1430.4).

use std::thread;
use std::time::Duration;

use mergus_ports::Clock as _;
use mergus_ports::real::RealClock;
use mergus_runtime::{Action, Interface as _, ListenError, Problem};
use serde_json::{Value, json};

use crate::support::{Answer, SOON, Site};

const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";

fn run(site: &Site, headers: &str, body: &str) -> Answer {
    let own = site.cookie();
    let changes = "X-Mergus-Request: 1\r\nContent-Type: application/json; charset=utf-8\r\n";
    let headers = format!("{own}{changes}{headers}");
    site.ask("POST", "/api/v1/actions/run", &headers, body)
}

#[test]
fn mg_req_1458_1_an_action_carries_the_trace_of_its_request() {
    let site = Site::with_session();
    for (header, trace) in [
        (
            format!("traceparent: 00-{TRACE}-b7ad6b7169203331-01\r\n"),
            Some(TRACE),
        ),
        ("traceparent: 00-xyz\r\n".to_owned(), None),
        (String::new(), None),
    ] {
        let answer = thread::scope(|scope| {
            let asked = scope.spawn(|| run(&site, &header, "{}"));
            let request = site.listening.asked(SOON).unwrap();
            assert_eq!(request.action, Action::Run);
            let given = request.trace.as_ref().map(ToString::to_string);
            assert_eq!(given.as_deref(), trace);
            (request.answer)(Ok("the-run".to_owned()));
            asked.join().unwrap()
        });
        // It answers the same, with a trace or without.
        assert_eq!(answer.status, 202);
        assert_eq!(answer.body, "{\"run_id\":\"the-run\"}");
        let served = site.listening.served();
        let last = served.last().unwrap();
        assert_eq!((last.route, last.status), ("/api/v1/actions/run", 202));
        assert_eq!(
            last.trace.as_ref().map(ToString::to_string).as_deref(),
            trace
        );
    }
}

#[test]
fn mg_req_1409_a_page_cannot_say_who_it_is() {
    let site = Site::with_session();
    for body in [
        "",
        "[]",
        "{\"actor\":\"ana\"}",
        "{\"env\":\"dev\"}",
        "not JSON",
    ] {
        let answer = run(&site, "", body);
        assert_eq!(answer.status, 400, "{body}");
        assert_eq!(
            answer.header("content-type"),
            Some("application/problem+json")
        );
    }
    assert!(site.listening.asked(Duration::ZERO).is_none());
}

#[test]
fn mg_req_1409_an_action_that_fails_says_why() {
    let site = Site::with_session();
    for (internal, status) in [(false, 409), (true, 500)] {
        let problem = Problem {
            code: "MG-0304".to_owned(),
            title: "The title".to_owned(),
            message: "what happened".to_owned(),
            hint: "what to do".to_owned(),
            location: Some("code/project.toml:2".to_owned()),
            internal,
        };
        let answer = thread::scope(|scope| {
            let asked = scope.spawn(|| run(&site, "", "{}"));
            let request = site.listening.asked(SOON).unwrap();
            (request.answer)(Err(problem));
            asked.join().unwrap()
        });
        assert_eq!(answer.status, status);
        let body: Value = serde_json::from_str(&answer.body).unwrap();
        let expected = json!({
            "type": "about:blank", "title": "The title", "status": status, "code": "MG-0304",
            "message": "what happened", "hint": "what to do", "location": "code/project.toml:2",
        });
        assert_eq!(body, expected);
    }
}

/// The stop waits for the request that writes, and for no other, and accepts nothing more.
#[test]
fn mg_req_1430_4_the_stop_waits_for_what_writes() {
    let site = Site::with_session();
    let mut half = site.connect();
    half.send(b"GET / HTTP/1.1\r\n").unwrap();
    let answer = thread::scope(|scope| {
        let asked = scope.spawn(|| run(&site, "", "{}"));
        let request = site.listening.asked(SOON).unwrap();
        let stopped = scope.spawn(|| site.listening.stop(SOON));
        // Once it refuses another browser, the stop is under way.
        let clock = RealClock::new();
        while listens_on(site.port) {
            assert!(clock.monotonic().elapsed() < SOON, "it goes on");
            thread::yield_now();
        }
        // Longer than the last answers have to leave.
        clock.sleep(Duration::from_millis(1_500));
        assert!(!stopped.is_finished());
        (request.answer)(Ok("the-run".to_owned()));
        let start = clock.monotonic().elapsed();
        stopped.join().unwrap();
        // It does not take the rest of its time, whatever the half request does.
        assert!(clock.monotonic().elapsed() - start < SOON / 2);
        asked.join().unwrap()
    });
    assert_eq!(answer.status, 202);
}

/// Whether the port of a server is still taken.
fn listens_on(port: u16) -> bool {
    let server = mergus_http::Server::with([]);
    matches!(server.listen(Some(port), "other"), Err(ListenError::InUse))
}

#[test]
fn mg_req_1430_4_the_stop_waits_no_longer_than_it_is_told() {
    let site = Site::with_session();
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut connection = site.connect();
            let (host, cookie) = (site.host(), site.cookie());
            let request = format!(
                "POST /api/v1/actions/run HTTP/1.1\r\nHost: {host}\r\n{cookie}X-Mergus-Request: 1\
                 \r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            );
            connection.send(request.as_bytes()).unwrap();
            // It gets no answer: the connection closes, or breaks.
            assert!(connection.receive(1).unwrap_or_default().is_empty());
        });
        let request = site.listening.asked(SOON).unwrap();
        site.listening.stop(Duration::from_millis(50));
        drop(request);
    });
}

#[test]
fn mg_req_1430_1_a_port_has_one_server() {
    let site = Site::new();
    assert!(listens_on(site.port));
    assert!(site.listening.address().starts_with("http://127.0.0.1:"));
    site.listening.stop(Duration::ZERO);
    let server = mergus_http::Server::with([]);
    assert!(server.listen(Some(site.port), "other").is_ok());
    // One that is dropped stops too.
    let Site { listening, port } = Site::new();
    drop(listening);
    assert!(!listens_on(port));
}
