//! Which commands meet the state of a project (MG-REQ-1541): the server of the interface does, and
//! what only reads the files of the project does not. And which are runs, and load raw.

#![cfg(test)]

use mergus_command::Command;

#[test]
fn mg_req_1541_2_the_commands_that_open_the_state_check_it() {
    for (command, needs, writes) in [
        (Command::Ui, true, true),
        (Command::Run, true, true),
        (Command::Schedule, true, true),
        (Command::Status, true, false),
        (Command::Validate, false, false),
    ] {
        let found = (command.needs_state(), command.writes_catalog());
        assert_eq!(found, (needs, writes), "{}", command.name());
    }
}

#[test]
fn mg_req_0756_2_a_load_is_a_run_that_only_loads() {
    let runs = &[0, 1, 6, 7, 10][..];
    for (command, journals, loads, codes) in [
        (Command::Run, true, true, runs),
        (Command::Backfill, true, true, runs),
        (Command::Load, true, true, runs),
        (Command::Promote, true, false, &[0, 1, 3, 4, 6, 7, 10]),
        (Command::Rollback, true, false, &[0, 1, 3, 4, 10]),
        (Command::Plan, false, false, &[0, 1, 10]),
        (Command::RunStatus, false, false, &[0, 1, 3, 7, 10]),
        (Command::Schedule, false, false, &[0, 1, 7, 10]),
        (Command::Test, false, false, &[0, 1, 2, 7, 10]),
    ] {
        let found = (command.journals(), command.loads(), command.exit_codes());
        assert_eq!(found, (journals, loads, codes), "{}", command.name());
    }
}
