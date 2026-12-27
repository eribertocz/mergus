//! MG-REQ-1002: no message of a command shows a value of its arguments that looks like a secret
//! (MG-REQ-0363).

use mergus_contracts::Text;
use mergus_ports::Timestamp;
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};
use serde_json::Value;

use super::{START, on_a_project};
use crate::commands::output::Output;
use crate::commands::table::Command;
use crate::{CommandError, Diagnostic, Done, Listener, Message, Transcript, perform};

/// The text in the place of a secret.
const PLACEHOLDER: &str = "<hidden>";

/// Hears everything: each message as it is shown, and each event.
#[derive(Default)]
struct Heard {
    messages: Vec<String>,
    events: Vec<Value>,
}

impl Listener for Heard {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        self.messages.push(format!("{message:?}"));
        if let Message::Event(event) = message {
            self.events.push(event.value().clone());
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

/// How the command of `words` ended, and the event `run_started` and the messages it gave.
fn performed(words: &[&str]) -> (Done, Value, String) {
    let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let mut heard = Heard::default();
    let mut ended = None;
    on_a_project(|ports, call, _| {
        let done = perform(ports, call, &words, &mut heard);
        ended = Some(done.unwrap_or_else(|stopped| *stopped.0));
    });
    let started = heard.events.first().cloned().unwrap_or_default();
    (ended.unwrap(), started, heard.messages.join("\n"))
}

/// The arguments that the event `run_started` of `mergus preview <words>` shows.
fn started(words: &[&str]) -> Vec<String> {
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let (files, random) = (SimFileSystem::new(), SimRandom::new(7));
    let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let mut heard = Heard::default();
    let mut output = Output::new(Box::new(&mut heard), true, (&clock, &files), &random);
    output.started(Command::Preview, &words).unwrap();
    drop(output);
    let shown = heard.events[0]["arguments"].as_array().unwrap();
    shown
        .iter()
        .map(|it| it.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn mg_req_1002_an_event_hides_the_secret_and_keeps_what_names_it() {
    let url = "postgres://u:hunter2@h/db";
    for (name, value) in [
        ("country=", url),
        ("country=a=", url),
        ("db_password=", "hunter2"),
        ("DB_PASSWORD=", "\"hunter2\""),
        ("db_password=", "a=hunter2"),
    ] {
        let given = format!("{name}{value}");
        let hidden = format!("{name}{PLACEHOLDER}");
        assert_eq!(started(&["--param", &given]), ["--param", &hidden]);
        let inline = started(&[&format!("--param={given}")]);
        assert_eq!(inline, [format!("--param={hidden}")]);
    }
    // An option names the value after it; one with its value names no other.
    assert_eq!(
        started(&["--db-password", "hunter2"]),
        ["--db-password", PLACEHOLDER]
    );
    for kept in [
        ["--param", "country=\"PE\""],
        ["--param", "url=https://example.com/a?b=c@d"],
        // What is before `=` names a value only when it is a name.
        ["--param", "note=the db_password=ten"],
        ["--db_password=secret:erp", "orders"],
        ["erp_token", "orders"],
    ] {
        assert_eq!(started(&kept), kept);
    }
}

#[test]
fn mg_req_1002_a_diagnostic_hides_the_secret_and_nothing_else() {
    let url = "postgres://u:hunter2@h/db";
    let (done, _, messages) = performed(&["new", "model", url]);
    let shown = &done.diagnostics[0];
    let message =
        format!("model name `{PLACEHOLDER}` is not a lowercase identifier; use `{PLACEHOLDER}`");
    assert_eq!(shown.message, message);
    assert!(!messages.contains("hunter2"), "{messages}");
    // A longer word is not the secret, whatever part of it the secret is.
    for part in ["select", "elect", "lector"] {
        let (done, _, _) = performed(&["ls", &format!("a://u:{part}@h")]);
        let message = &done.diagnostics[0].message;
        assert!(
            message.to_string().contains("is not a selector:"),
            "{part}: {message}"
        );
    }
    let (_, started, _) = performed(&["ls", "--env", url]);
    assert_eq!(started["environment"], PLACEHOLDER);
}

/// The hint and the next steps of a diagnostic, one without an event, and an error that no
/// event can carry.
#[test]
fn mg_req_1002_every_part_of_a_diagnostic_is_hidden() {
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let (files, random) = (SimFileSystem::new(), SimRandom::new(7));
    let mut heard = Heard::default();
    let mut output = Output::new(Box::new(&mut heard), true, (&clock, &files), &random);
    let warning = Diagnostic {
        hint: Some(Text::verbatim("Give a://u:hunter2@h again.")),
        next: vec![
            ["mergus", "ls", "a://u:hunter2@h"]
                .map(str::to_owned)
                .to_vec(),
        ],
        ..Diagnostic::warning_of_code("MG-1101", Text::verbatim("no `a://u:hunter2@h`, hunter2"))
    };
    output.aside(&warning).unwrap();
    output.hide(&["ls".to_owned(), "a://u:hunter2@h".to_owned()]);
    output.diagnostic(&warning).unwrap();
    output.aside(&warning).unwrap();
    output.internal(&CommandError::Internal(Text::verbatim(
        "no a://u:hunter2@h",
    )));
    let shown = output.done(10).diagnostics;
    drop(output);
    assert_eq!(
        shown[0].message,
        format!("no `{PLACEHOLDER}`, {PLACEHOLDER}")
    );
    let hint = format!("Give {PLACEHOLDER} again.");
    assert_eq!(shown[0].hint, Some(Text::verbatim(hint)));
    assert_eq!(shown[0].next, [["mergus", "ls", PLACEHOLDER]]);
    let internal = format!("internal error: no {PLACEHOLDER}");
    assert_eq!(shown[1].message, internal);
    let known = |message: &String| message.contains("hunter2");
    let known: Vec<bool> = heard.messages.iter().map(known).collect();
    // Before the arguments are known, the first diagnostic says what it is given.
    assert!(
        known[1] && known[2..].iter().all(|known| !known),
        "{known:?}"
    );
}
