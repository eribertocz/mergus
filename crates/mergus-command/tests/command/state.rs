//! Which commands meet the state of a project (MG-REQ-1541): the server of the interface does, and
//! what only reads the files of the project does not.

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
        (Command::Migrate, false, false),
    ] {
        let found = (command.needs_state(), command.writes_catalog());
        assert_eq!(found, (needs, writes), "{}", command.name());
    }
}
