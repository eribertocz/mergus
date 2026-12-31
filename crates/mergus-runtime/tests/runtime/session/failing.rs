//! What a run leaves when it cannot go on.

use std::path::Path;

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem as _, PortError};
use mergus_runtime::{CommandError, Done, Listener, Message, Request as _, RunRequest, Transcript};

use super::running::SHOP;
use super::{Machine, ROOT};

/// Does something at each message.
struct Acting<F>(F);

impl<F: FnMut(Message<'_>) -> Result<(), CommandError>> Listener for Acting<F> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        (self.0)(message)
    }

    fn transcript(&mut self) -> Transcript {
        Transcript::default()
    }

    fn replay(&mut self, _: &Transcript) -> Result<(), CommandError> {
        Ok(())
    }
}

/// Whether `message` is the event `kind`.
#[cfg(test)]
fn is_event(message: &Message<'_>, kind: &str) -> bool {
    matches!(message, Message::Event(event) if event.value()["type"] == kind)
}

/// A run of `machine` during which `act` is done at each event.
#[cfg(test)]
fn run(machine: &mut Machine, act: impl FnMut(Message<'_>) -> Result<(), CommandError>) -> Done {
    machine.call(&["run".to_owned()], |ports, call, _| {
        let request = RunRequest::new([]).unwrap();
        mergus_runtime::run(ports, call, &request, &mut Acting(act))
    })
}

/// A run that cannot work holds its lease until it says so, like any other.
#[test]
fn mg_req_1102_6_a_run_that_cannot_work_holds_its_lease_until_it_is_reported() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    let lease = Path::new(ROOT).join("mergus/published/catalog/envs/prod/.lease");
    let files = machine.files.clone();
    let mut held = Vec::new();
    let done = run(&mut machine, |message| {
        if is_event(&message, "plan_ready") {
            return Err(CommandError::Port(PortError::Cancelled));
        }
        if matches!(message, Message::Unexpected(_) | Message::Diagnostic(_)) {
            held.push(files.exists(&lease).unwrap());
        }
        Ok(())
    });
    assert_ne!(done.exit_code, 0);
    assert_eq!(held, [true]);
    assert!(!machine.files.exists(&lease).unwrap());
}

/// A run without gold models whose intermediates cannot be stored fails.
#[test]
fn mg_req_0531_1_an_intermediate_that_cannot_be_stored_fails_the_run() {
    let mut machine = Machine::new(&SHOP[1..3]);
    if !machine.has_lake() {
        return;
    }
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n",
    );
    // Its store does not exist yet, and something else is where its catalog goes.
    let catalog = machine.directory.join("gold").join("catalog.sqlite");
    let done = run(&mut machine, |message| {
        if is_event(&message, "step_finished") {
            RealFileSystem.create_dir_all(&catalog).unwrap();
        }
        Ok(())
    });
    assert_ne!(done.exit_code, 0);
    let codes: Vec<_> = done.diagnostics.iter().map(|found| found.code).collect();
    assert_eq!(codes, ["MG-0902"], "{done:?}");
}
