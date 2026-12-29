//! The commands that care for the state and the files of a project.

use std::path::Path;

use mergus_ports::FileSystem as _;

use super::{Machine, ROOT, ask, assert_story, files_of, flag, option, word};

/// A project whose gold is in the project.
const PROJECT: &str = "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n";

#[test]
fn mg_req_1551_a_copy_is_whole_or_says_what_it_lacks() {
    let mut machine = Machine::new(&[
        ("project.toml", PROJECT),
        ("gold/catalog/state_version", "{\"state_version\":2}"),
        ("models/orders.sql", "SELECT 1 AS id\n"),
    ]);
    let (project, copy) = (Path::new(ROOT), Path::new("/copy"));
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    machine.copy(project, &copy.join("project"));
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    // A project it refuses is still read for the other findings.
    let refused = PROJECT.replace("name", "colour = 1\nname");
    let written = copy.join("project/project.toml");
    machine.files.write(&written, refused.as_bytes()).unwrap();
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    machine.copy(project, &copy.join("project"));
    machine.copy(&project.join("gold"), &copy.join("gold"));
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    ask!(machine, run, RunRequest);
    machine.copy(&project.join(".mergus"), &copy.join("project/.mergus"));
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    assert_story!(machine, "backup");
}

#[test]
fn mg_req_1541_only_the_roots_a_command_writes_are_marked() {
    let mut machine = Machine::new(&[(
        "project.toml",
        "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n\
         [environments.staging.gold]\nprofile = \"local\"\nlocation = \"staging\"\n\
         [environments.dev.gold]\nprofile = \"local\"\nlocation = \"dev\"\n",
    )]);
    ask!(machine, status, StatusRequest);
    let yes = || flag("--yes");
    let to = option("--to", "dev");
    ask!(machine, promote, PromoteRequest, word("staging"), to, yes());
    ask!(machine, rollback, RollbackRequest, word("staging"), yes());
    assert_story!(machine, "marked");
}

#[test]
fn mg_req_1541_2_state_of_another_version_is_left_alone() {
    let mut machine = Machine::new(&[
        ("project.toml", "name = \"shop\"\n"),
        ("models/orders.sql", "SELECT 1 AS id\n"),
        (".mergus/state_version", "{\"state_version\":3}"),
    ]);
    let refused = ask!(machine, run, RunRequest);
    assert_ne!(refused.exit_code, 0);
    let state = Path::new(ROOT).join(".mergus");
    let kept = files_of(&machine.files, &state).into_keys();
    assert_eq!(kept.collect::<Vec<_>>(), [state.join("state_version")]);
    // A command that needs no state does not look at it.
    let read = ask!(machine, ls, LsRequest);
    assert_eq!(read.exit_code, 0);
}
