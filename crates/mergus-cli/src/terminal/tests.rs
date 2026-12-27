//! What each style shows of what a command says (MG-REQ-0261, MG-REQ-1347.3).

use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
use mergus_contracts::generated::mergus_ui_v1::MergusUi;
use mergus_contracts::{Contract as _, Language, Text, validate};
use mergus_runtime::{
    Call, Command, Listener, Message, Outcome, Verbosity, on_this_machine, perform,
};
use serde_json::{Value, json};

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
        language: Language::English,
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
        language: Language::English,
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
        terminal
            .hear(Message::Progress(&Text::verbatim("decision")))
            .unwrap();
        terminal
            .hear(Message::Note(&Text::verbatim("note")))
            .unwrap();
    };
    let quiet = shown((Mode::Plain, Verbosity::Quiet), says);
    assert_eq!(quiet, (String::new(), String::new()));
    let rolled_back = MergusRollback {
        contract: MergusRollback::NAME.to_owned(),
        contract_version: i64::from(MergusRollback::VERSION),
        environment: "prod".to_owned(),
        withdrawn_manifest_id: "a".repeat(64),
        manifest_id: "b".repeat(64),
        published_at: "2026-11-22T23:15:14.000Z".to_owned(),
        dry_run: false,
    };
    let rolled_back = Outcome::Document(validate(&rolled_back).unwrap());
    let quiet = shown((Mode::Plain, Verbosity::Quiet), |terminal| {
        terminal.hear(Message::Outcome(&rolled_back)).unwrap();
    });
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

/// An error of Mergus itself is one line of the standard error, quiet or not.
#[test]
fn mg_req_1347_3_an_unexpected_error_is_always_shown() {
    let unexpected = Text::verbatim("mergus: the disk is full");
    for verbosity in [Verbosity::Quiet, Verbosity::Normal] {
        let said = shown((Mode::Plain, verbosity), |terminal| {
            terminal.hear(Message::Unexpected(&unexpected)).unwrap();
        });
        assert_eq!(
            said,
            (String::new(), "mergus: the disk is full\n".to_owned())
        );
    }
}

/// The address of the interface is said by every style: without it nobody gets in.
#[test]
fn mg_req_1430_5_every_style_says_the_address() {
    let address = "http://127.0.0.1:4173/#0a";
    let document = MergusUi {
        contract: MergusUi::NAME.to_owned(),
        contract_version: i64::from(MergusUi::VERSION),
        address: address.to_owned(),
    };
    let document = Outcome::Document(validate(&document).unwrap());
    let only = |text: &str| (format!("{text}\n"), String::new());
    for verbosity in [Verbosity::Normal, Verbosity::Quiet] {
        let said = shown((Mode::Plain, verbosity), |terminal| {
            terminal.hear(Message::Outcome(&document)).unwrap();
        });
        assert_eq!(said, only(address));
    }
    // A program gets it before the command ends, and nothing after it.
    let whole = json!({"contract": "mergus_ui", "contract_version": 1, "address": address});
    let events = shown((Mode::Events, Verbosity::Normal), |terminal| {
        terminal.command = Some(Command::Ui);
        terminal.event(&json!({"type": "run_started"})).unwrap();
        terminal.hear(Message::Outcome(&document)).unwrap();
        terminal.event(&json!({"type": "run_finished"})).unwrap();
    });
    assert_eq!(serde_json::from_str::<Value>(&events.0).unwrap(), whole);
    assert_eq!((events.0.lines().count(), events.1.as_str()), (1, ""));
}

/// The document of any other command waits for its end, which may be an error.
#[test]
fn mg_req_0261_1_a_document_waits_for_the_end_of_its_command() {
    let (stdout, _) = shown((Mode::Events, Verbosity::Normal), |terminal| {
        terminal.command = Some(Command::Status);
        terminal.event(&json!({"type": "run_started"})).unwrap();
        terminal.hear(Message::Outcome(&schema())).unwrap();
        let finished = json!({"type": "run_finished", "exit_code": 1});
        terminal.event(&finished).unwrap();
    });
    assert!(!stdout.contains("mergus_cli"), "{stdout}");
    assert_eq!(stdout.lines().count(), 2);
}

/// The manifest of the pieces is the one object that a host reads, in every style.
#[test]
fn mg_req_1440_every_style_says_the_pieces() {
    let manifest = json!({"module": "mergus", "pieces": []});
    let pieces = Outcome::Pieces(manifest.clone());
    for mode in [Mode::Plain, Mode::Events] {
        let (stdout, stderr) = shown((mode, Verbosity::Normal), |terminal| {
            terminal.hear(Message::Outcome(&pieces)).unwrap();
        });
        assert_eq!((stdout, stderr.as_str()), (format!("{manifest}\n"), ""));
    }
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
            left: left.iter().map(|&text| Text::verbatim(text)).collect(),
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
    let asked = mergus_runtime::help(&["run", "--help"].map(str::to_owned)).unwrap();
    let usage = asked.render(Language::English);
    let help = Outcome::Help(asked);
    for mode in [Mode::Plain, Mode::Events] {
        let (stdout, _) = shown((mode, Verbosity::Quiet), |terminal| {
            let version = Outcome::Version("1.2.3");
            terminal.hear(Message::Outcome(&version)).unwrap();
            terminal.hear(Message::Outcome(&help)).unwrap();
        });
        assert_eq!(stdout, format!("mergus 1.2.3\n{usage}"));
    }
}
