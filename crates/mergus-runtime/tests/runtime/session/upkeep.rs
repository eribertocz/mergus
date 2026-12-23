//! The commands that care for the state and the files of a project.

use std::path::Path;

use mergus_ports::FileSystem as _;

use super::{Machine, ROOT, ask, assert_story, files_of, flag, option, word};

/// A project whose gold is in the project.
const PROJECT: &str = "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n";

/// A pending record as 0.8 wrote it, without a state version.
const RECORD: &str =
    r#"{"manifest_id":"1111111111111111111111111111111a","run_id":"r08","tables":["gold.a"]}"#;

#[test]
fn mg_req_1553_the_state_of_an_older_version_is_migrated_and_restored() {
    let mut machine = Machine::new(&[
        ("project.toml", PROJECT),
        (".mergus/work/candidates/kept", ""),
        ("gold/catalog/manifests/m.json", "{}"),
        ("gold/catalog/envs/prod/pending/r08.json", RECORD),
    ]);
    ask!(machine, status, StatusRequest);
    ask!(machine, migrate, MigrateRequest, flag("--dry-run"));
    ask!(machine, migrate, MigrateRequest);
    ask!(machine, migrate, MigrateRequest);
    ask!(
        machine,
        migrate,
        MigrateRequest,
        flag("--rollback"),
        flag("--dry-run")
    );
    ask!(machine, migrate, MigrateRequest, flag("--rollback"));
    ask!(machine, migrate, MigrateRequest, flag("--rollback"));
    machine.write(".mergus/state_version", "{\"state_version\":2}");
    ask!(machine, migrate, MigrateRequest);
    assert_story!(machine, "migrate");
}

#[test]
fn mg_req_1554_the_deprecated_forms_of_a_project_are_rewritten() {
    let mut machine = Machine::new(&[
        ("project.toml", "name = \"shop\" # ours\n"),
        ("models/orders.sql", "SELECT 1 AS id\n"),
        (
            "models/gold/trade/days.sql",
            "SELECT DATE '2026-01-02' AS day\n",
        ),
        (
            "models/gold/trade/mergus.toml",
            "[days]\npartition_by = \"day:month\" # by month\n",
        ),
        (
            "models/mergus.toml",
            "[orders]\nchecks = [\n  \"not_null(id)\", # the key\n  \"warn expr('id > 1')\",\n]\n\
             [all]\nchecks = [\"freshness(id, max=1d)\", \"freshness(id, max=2d)\"]\n",
        ),
        (
            "sources/till.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = \"secret:till\"\n\
             [tables.sales]\n",
        ),
    ]);
    ask!(
        machine,
        migrate,
        MigrateRequest,
        flag("--project"),
        flag("--dry-run")
    );
    ask!(machine, migrate, MigrateRequest, flag("--project"));
    ask!(machine, migrate, MigrateRequest, flag("--project"));
    assert_story!(machine, "migrate_project");
}

#[test]
fn mg_req_1551_a_copy_is_whole_or_says_what_it_lacks() {
    let mut machine = Machine::new(&[
        ("project.toml", PROJECT),
        ("gold/catalog/state_version", "{\"state_version\":1}"),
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
        (".mergus/state_version", "{\"state_version\":2}"),
    ]);
    let refused = ask!(machine, run, RunRequest);
    assert_ne!(refused.exit_code, 0);
    let state = Path::new(ROOT).join(".mergus");
    let kept = files_of(&machine.files, &state).into_keys();
    assert_eq!(kept.collect::<Vec<_>>(), [state.join("state_version")]);
}
