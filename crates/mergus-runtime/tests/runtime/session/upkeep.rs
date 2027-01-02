//! The commands that care for the state and the files of a project.

use std::path::Path;

use mergus_ports::FileSystem as _;

use super::{Machine, ROOT, ask, assert_story, files_of, flag, option, word};

/// Where a project says the version of what Mergus keeps (MG-REQ-1541).
const VERSION: &str = "mergus/published/catalog/state_version";

/// A project whose store is outside its folder.
const PROJECT: &str = "name = \"shop\"\n[warehouse]\nlocation = \"../store\"\n";

#[test]
fn mg_req_1551_a_copy_is_whole_or_says_what_it_lacks() {
    let mut machine = Machine::new(&[
        ("code/project.toml", PROJECT),
        (VERSION, "{\"state_version\":2}"),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
    ]);
    let (project, copy) = (Path::new(ROOT), Path::new("/copy"));
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    machine.copy(project, &copy.join("project"));
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    // A project it refuses is still read for the other findings.
    let refused = PROJECT.replace("name", "colour = 1\nname");
    let written = copy.join("project/code/project.toml");
    machine.files.write(&written, refused.as_bytes()).unwrap();
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    machine.copy(project, &copy.join("project"));
    machine
        .files
        .create_dir_all(&copy.join("warehouse"))
        .unwrap();
    ask!(machine, backup_verify, BackupVerifyRequest, word("/copy"));
    assert_story!(machine, "backup");
}

#[test]
fn mg_req_1541_only_the_roots_a_command_writes_are_marked() {
    let mut machine = Machine::new(&[(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"gold\"\n\
         [environments.staging.warehouse]\nlocation = \"staging\"\n\
         [environments.dev]\n",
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
        ("code/project.toml", "name = \"shop\"\n"),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
        (VERSION, "{\"state_version\":3}"),
    ]);
    let refused = ask!(machine, run, RunRequest);
    assert_ne!(refused.exit_code, 0);
    let state = Path::new(ROOT).join("mergus");
    let kept = files_of(&machine.files, &state).into_keys();
    assert_eq!(kept.collect::<Vec<_>>(), [Path::new(ROOT).join(VERSION)]);
    // A command that needs no state does not look at it.
    let read = ask!(machine, ls, LsRequest);
    assert_eq!(read.exit_code, 0);
}
