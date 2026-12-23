//! What each style shows of what a command says (MG-REQ-0261, MG-REQ-1347.3).

use mergus_runtime::{
    Call, Command, Listener, Message, Outcome, Verbosity, on_this_machine, perform,
};
use serde_json::json;

use super::{Style, Terminal};
use crate::mode::Mode;

/// The standard output and the standard error of what `says` tells a terminal of `mode` and
/// `verbosity`.
fn shown(
    (mode, verbosity): (Mode, Verbosity),
    says: impl FnOnce(&mut Terminal<'_>),
) -> (String, String) {
    let style = Style {
        mode,
        color: false,
        verbosity,
        recorded: false,
    };
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    says(&mut Terminal::new(style, &mut stdout, &mut stderr));
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(stdout), text(stderr))
}

/// The document of `mergus schema init`, which only programs read.
fn schema() -> Outcome {
    let words = ["schema", "init"].map(str::to_owned);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let style = Style {
        mode: Mode::Plain,
        color: false,
        verbosity: Verbosity::Normal,
        recorded: false,
    };
    let mut terminal = Terminal::new(style, &mut stdout, &mut stderr);
    let done =
        on_this_machine(|ports| perform(ports, &Call::default(), &words, &mut terminal).unwrap());
    done.outcome.unwrap()
}

#[test]
fn mg_req_1347_3_quiet_shows_no_answer_but_a_document_for_programs() {
    let formatted = Outcome::Formatted {
        changed: vec!["models/a.sql".to_owned()],
    };
    let says = |terminal: &mut Terminal<'_>| {
        terminal.hear(Message::Outcome(&formatted)).unwrap();
        terminal.hear(Message::Progress("decision")).unwrap();
        terminal.hear(Message::Note("note")).unwrap();
    };
    let quiet = shown((Mode::Plain, Verbosity::Quiet), says);
    assert_eq!(quiet, (String::new(), String::new()));
    let normal = shown((Mode::Plain, Verbosity::Normal), says);
    let stdout = "models/a.sql\ndecision\n".to_owned();
    assert_eq!(normal, (stdout, "note\n".to_owned()));

    let says = |terminal: &mut Terminal<'_>| {
        terminal.hear(Message::Outcome(&schema())).unwrap();
    };
    let quiet = shown((Mode::Plain, Verbosity::Quiet), says);
    let normal = shown((Mode::Plain, Verbosity::Normal), says);
    assert!(quiet.0.contains("\"mergus_cli\""), "{}", quiet.0);
    assert_eq!(quiet, normal);
}

#[test]
fn mg_req_1348_a_program_reads_the_schema_alone() {
    let events = (Mode::Events, Verbosity::Normal);
    let (stdout, _) = shown(events, |terminal| {
        terminal.hear(Message::Outcome(&schema())).unwrap();
    });
    assert_eq!(stdout.lines().count(), 1);
    assert!(stdout.contains("\"mergus_cli\""), "{stdout}");
}

#[test]
fn mg_req_0261_1_a_command_shows_its_document_or_its_events() {
    let started = json!({"type": "run_started"});
    let finished = |code: u8| json!({"type": "run_finished", "exit_code": code});
    let document = json!({"contract": "mergus_status"});
    let ends = |command, code| {
        let events = (Mode::Events, Verbosity::Normal);
        shown(events, |terminal| {
            terminal.command = Some(command);
            terminal.event(&started).unwrap();
            terminal.document(&document).unwrap();
            terminal.event(&finished(code)).unwrap();
        })
        .0
    };
    assert_eq!(ends(Command::Status, 0), format!("{document}\n"));
    let both = format!("{started}\n{}\n", finished(1));
    assert_eq!(ends(Command::Status, 1), both);
    let all = format!("{started}\n{document}\n{}\n", finished(0));
    assert_eq!(ends(Command::Validate, 0), all);
}

#[test]
fn mg_req_0748_5_a_scheduler_shows_only_the_events_of_its_runs() {
    let events = (Mode::Events, Verbosity::Normal);
    let (stdout, stderr) = shown(events, |terminal| {
        terminal.command = Some(Command::Schedule);
        terminal.event(&json!({"type": "run_started"})).unwrap();
        terminal.hear(Message::Relayed("{\"run\":1}")).unwrap();
        terminal.hear(Message::OnlyRelayed).unwrap();
        terminal.event(&json!({"type": "run_finished"})).unwrap();
    });
    assert_eq!((stdout.as_str(), stderr.as_str()), ("{\"run\":1}\n", ""));
}

#[test]
fn mg_req_1554_a_program_reads_what_migrate_project_changed_and_left() {
    let object = |left: &[&str]| {
        super::object(&Outcome::ProjectMigrated {
            changed: vec!["project.toml".to_owned()],
            left: left.iter().map(|&text| text.to_owned()).collect(),
            dry_run: false,
        })
    };
    assert_eq!(object(&[]), Some(json!({"changed": ["project.toml"]})));
    let both = json!({"changed": ["project.toml"], "left": ["why"]});
    assert_eq!(object(&["why"]), Some(both));
}

#[test]
fn mg_req_1541_a_program_reads_how_the_state_was_migrated() {
    let migrated = Outcome::StateMigrated {
        from: 1,
        to: 2,
        backup: Some("backup".into()),
        changed: vec!["ops".to_owned()],
    };
    let object = json!({"from": 1, "to": 2, "backup": "backup", "changed": ["ops"]});
    assert_eq!(super::object(&migrated), Some(object));
}

/// Also with `--json`: it is one line of text, not a document.
#[test]
fn mg_req_1354_1_every_style_shows_the_version_and_the_help_alone() {
    let help = Outcome::Help("Usage\n".to_owned());
    for mode in [Mode::Plain, Mode::Events] {
        let (stdout, _) = shown((mode, Verbosity::Quiet), |terminal| {
            let version = Outcome::Version("1.2.3");
            terminal.hear(Message::Outcome(&version)).unwrap();
            terminal.hear(Message::Outcome(&help)).unwrap();
        });
        assert_eq!(stdout, "mergus 1.2.3\nUsage\n");
    }
}
