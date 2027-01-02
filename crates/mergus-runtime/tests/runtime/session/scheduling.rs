//! The scheduler, stopped once it started a run.

use std::path::PathBuf;

use mergus_ports::{CancelToken, Child, PortError, ProcessCommand, Spawner};
use mergus_sim::{SimChildScript, SimSpawner};

use super::{Machine, ask, assert_story, flag};

/// Starts the children of a [`SimSpawner`], and gives Ctrl-C once one started.
pub(super) struct Interrupting<'a>(pub(super) &'a SimSpawner, pub(super) CancelToken);

impl Spawner for Interrupting<'_> {
    fn spawn(&self, command: &ProcessCommand) -> Result<Box<dyn Child>, PortError> {
        let child = self.0.spawn(command);
        self.1.cancel();
        child
    }

    fn own_id(&self) -> u32 {
        self.0.own_id()
    }

    fn current_exe(&self) -> Result<PathBuf, PortError> {
        self.0.current_exe()
    }

    fn on_termination(&self, token: CancelToken) {
        self.0.on_termination(token);
    }
}

#[test]
fn mg_req_0748_5_the_scheduler_says_its_decisions_and_relays_its_runs() {
    let mut machine = Machine::new(&[
        (
            "code/project.toml",
            "name = \"shop\"\n[[triggers]]\nname = \"often\"\ncron = \"* * * * *\"\n",
        ),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
        // No Python reads the inputs of the model.
        (
            "code/models/rated.model.yaml",
            "pauta: 1\nname: intermediate.rated\ninputs: {orders: intermediate.orders}\n\
             code: {python: {file: rated.py, function: rated}}\ncolumns: {id: int32}\n",
        ),
        (
            "code/models/rated.py",
            "def rated(orders):\n    return orders\n",
        ),
    ]);
    machine.spawner.push(SimChildScript {
        stdout: "{\"type\":\"run_started\"}\n".to_owned(),
        code: Some(0),
        ..SimChildScript::default()
    });
    ask!(machine, schedule, ScheduleRequest, flag("--json"));
    ask!(machine, schedule_status, ScheduleStatusRequest);
    assert_story!(machine, "scheduled");
}
