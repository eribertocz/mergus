//! MG-REQ-1319: the language of a person, from the command line, a variable or the system, and
//! what a variable that names none stops.

use mergus_contracts::Language;
use mergus_ports::Environment as _;
use mergus_sim::SimEnvironment;

use super::{ROOT, environment, on_a_project, project};
use crate::commands::language::{invalid, language};
use crate::commands::project::ProjectEnvironment;
use crate::{
    CommandError, Listener, Message, Request as _, Transcript, ValidateRequest, perform, validate,
};

/// The words of `line`.
fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

/// An environment with `variables`.
fn having(variables: &[(&str, &str)]) -> SimEnvironment {
    SimEnvironment::new(variables.iter().copied(), None).with_current_dir(ROOT)
}

#[test]
fn mg_req_1319_1_the_first_place_that_names_a_language_wins() {
    let of = |line: &str, variables: &[(&str, &str)]| language(&words(line), &having(variables));
    let (english, spanish) = (Language::English, Language::Spanish);
    assert_eq!(of("run", &[]), english);
    assert_eq!(of("run --lang es", &[("MERGUS_LANG", "en")]), spanish);
    assert_eq!(of("run", &[("MERGUS_LANG", "es"), ("LANG", "en")]), spanish);
    assert_eq!(
        of("run", &[("LC_ALL", ""), ("LANG", "es_PE.UTF-8")]),
        spanish
    );
    assert_eq!(of("run", &[("LC_ALL", "C"), ("LANG", "es")]), english);
    let displayed = having(&[]).with_display_language("es-PE");
    assert_eq!(language(&words("run"), &displayed), spanish);
}

#[test]
fn mg_req_1319_1_a_variable_that_names_no_language_is_said_once() {
    let found = |line: &str, given: &str| {
        let found = invalid(&words(line), &having(&[("MERGUS_LANG", given)]));
        found.map(|found| (found.code, found.warning))
    };
    assert_eq!(found("run", "fr"), Some(("MG-1301", false)));
    assert_eq!(found("run --json", "fr"), Some(("MG-1301", true)));
    for (line, given) in [
        ("run", ""),
        ("run", "es"),
        ("run --lang en", "fr"),
        ("run --lang=en", "fr"),
    ] {
        assert_eq!(found(line, given), None, "{line}: {given}");
    }
}

#[test]
fn mg_req_1319_1_a_variable_that_names_no_language_stops_a_command() {
    on_a_project(|machine, call, listener| {
        let request = ValidateRequest::new([]).unwrap();
        for (given, exit_code) in [("es", 0), ("fr", 1)] {
            let environment =
                SimEnvironment::new([("MERGUS_LANG", given)], None).with_current_dir("/work/shop");
            let ports = crate::Ports {
                environment: &environment,
                ..*machine
            };
            let ended = validate(&ports, call, &request, listener);
            let ended = ended.map_or_else(|stopped| stopped.0.exit_code, |done| done.exit_code);
            assert_eq!(ended, exit_code, "{given}");
        }
    });
}

#[test]
fn mg_req_1319_1_a_project_file_does_not_change_the_language_of_the_system() {
    for displayed in ["es-PE", "en-US"] {
        let inner = &environment().with_display_language(displayed);
        let read = ProjectEnvironment { inner, root: None }.display_language();
        assert_eq!(read.as_deref(), Some(displayed));
    }
}

/// Keeps the message and the hint of the events that have them.
#[derive(Default)]
struct Messages(Vec<[String; 2]>);

impl Listener for Messages {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if let Message::Event(event) = message {
            let said = |member: &str| Some(event.value()[member].as_str()?.to_owned());
            let said = said("message").zip(said("hint"));
            self.0.extend(said.map(|(message, hint)| [message, hint]));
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

/// Only `--lang` changes the messages of the events, which programs read.
#[test]
fn mg_req_1320_1_the_events_are_in_the_language_of_the_command_line() {
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int64}\n",
        ),
        ("code/models/orders.sql", "SELECT id FROM nothing\n"),
    ]);
    on_a_project(|machine, call, _| {
        let said = |line: &str| {
            let ports = crate::Ports {
                environment: &having(&[("MERGUS_LANG", "es")]),
                files: &files,
                ..*machine
            };
            let mut messages = Messages::default();
            assert!(perform(&ports, call, &words(line), &mut messages).is_err());
            assert!(!messages.0.is_empty());
            messages.0
        };
        let english = said("validate --json");
        assert_eq!(said("validate --json --lang en"), english);
        for (spanish, english) in said("validate --json --lang es").iter().zip(&english) {
            assert_ne!(spanish[0], english[0]);
            assert_ne!(spanish[1], english[1]);
        }
    });
}
