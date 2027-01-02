//! What the other commands see of a move of the catalog, and what a person is told of it
//! (MG-REQ-0535).

use std::path::Path;

use mergus_contracts::Text;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem as _, PortError, Timestamp};
use mergus_sim::{ClockFaults, SimClock};
use mergus_upkeep::{Copied, MoveError, ProjectMove, hold_writers, moved_since};

use crate::moving_there::{TOML, World};

/// MG-REQ-0535.1: a command waits for a move, and then its catalog is a former one.
#[test]
fn mg_req_0535_1_a_command_waits_for_a_move() {
    let Some(world) = World::new("waits") else {
        return;
    };
    let start = Timestamp::from_unix_nanos(0);
    let clock = SimClock::new(1, start, ClockFaults::default());
    let work = world.root.join("work");
    let here = (world.root.as_path(), work.as_path());
    let ports = (&RealFileSystem as _, &clock as _);
    let read = world.read();
    assert!(!moved_since(ports, here, &read));
    let held = hold_writers(&RealFileSystem, &work).unwrap();
    assert!(held.is_some());
    assert!(moved_since(ports, here, &read));
    drop(held);
    assert!(!moved_since(ports, here, &read));
    // A change of anything else is no move; one of the catalog is.
    let toml = world.root.join("code/project.toml");
    let write = |text: &str| RealFileSystem.write(&toml, text.as_bytes()).unwrap();
    write(&format!("{TOML}[operations]\ndetail_days = 3\n"));
    assert!(!moved_since(ports, here, &read));
    let (text, _) = world.moved(&read, Some("lake"));
    write(&text);
    assert!(moved_since(ports, here, &read));
}

/// MG-REQ-0535 and MG-REQ-0538.3: what a person is told, from the folder of the project.
#[test]
fn mg_req_0535_1_what_is_copied_is_said_with_its_places() {
    let Some(world) = World::new("said") else {
        return;
    };
    let from = world.read();
    let (text, to) = world.moved(&from, Some("lake"));
    let project = world.between((&from, &to), &text);
    let copied = Copied {
        tables: 11,
        versions: 12,
        files: 13,
        operations: 14,
    };
    let lines = project.lines(copied);
    let said: Vec<String> = lines.iter().map(ToString::to_string).collect();
    assert_eq!(said.len(), 2);
    let old = Path::new("old")
        .join("catalog.sqlite")
        .display()
        .to_string();
    assert!(
        said[0].contains(&old) && said[0].contains("lake"),
        "{said:?}"
    );
    assert!(
        !said[0].contains(&world.root.display().to_string()),
        "{said:?}"
    );
    let counts = ["11", "12", "13", "14"];
    assert!(
        counts.iter().all(|count| said[1].contains(count)),
        "{said:?}"
    );
    let result = project.result(copied, None);
    assert_eq!((result.moved, result.kept.len()), (false, 0));
    assert_eq!(result.from, old);
    let result = project.result(copied, Some(&["kept".to_owned()]));
    assert_eq!((result.moved, result.kept), (true, vec!["kept".to_owned()]));
}

/// MG-REQ-0535.5: only what a move kept is a former catalog.
#[test]
fn mg_req_0535_5_only_what_a_move_kept_is_told() {
    let Some(world) = World::new("kept") else {
        return;
    };
    let folder = world.root.join("old");
    RealFileSystem.create_dir_all(&folder).unwrap();
    let write = |name: &str| RealFileSystem.write(&folder.join(name), b"four").unwrap();
    for name in [
        "catalog.sqlite",
        "notes.before-2.txt",
        "catalog.before-2.sqlite",
    ] {
        write(name);
    }
    let kept = Path::new("old").join("catalog.before-2.sqlite");
    let kept = (kept.display().to_string(), Some(4));
    assert_eq!(world.former(), [kept]);
}

/// MG-REQ-0535: a failure of a server keeps the code that says what to put right.
#[test]
fn mg_req_0535_a_failure_that_says_what_to_put_right_keeps_its_code() {
    let code = |source: PortError| {
        let doing = Text::verbatim("copying");
        let source = Box::new(source);
        MoveError::Failed { doing, source }.code()
    };
    let detail = "another writer".to_owned();
    assert_eq!(code(PortError::Contended { detail }), "MG-0515");
    let catalog = "store".to_owned();
    let encrypted = true;
    assert_eq!(
        code(PortError::OtherEncryption { catalog, encrypted }),
        "MG-0512"
    );
    assert_eq!(
        code(PortError::Refused {
            said: "full".to_owned(),
            line: None,
        }),
        "MG-0516"
    );
    assert_eq!(MoveError::Busy.code(), "MG-0516");
}

/// MG-REQ-0535: a project that ran nothing yet moves too: it has no operations, or no store either.
#[test]
fn mg_req_0535_a_project_that_never_ran_moves() {
    let Some(world) = World::new("never-ran") else {
        return;
    };
    let old = world.root.join("old");
    let one_less = |name: &str| {
        RealFileSystem.remove_file(&old.join(name)).unwrap();
        world.check().unwrap()
    };
    let copied = one_less("operations.sqlite");
    assert_eq!((copied.tables, copied.operations), (2, 0));
    assert_eq!(one_less("catalog.sqlite"), Copied::default());
    let (copied, _) = world.goes(Some("lake")).unwrap();
    assert_eq!(copied, Copied::default());
}

/// MG-REQ-0535.3: the mark of a copy is that of one project, in one folder.
#[test]
fn mg_req_0535_3_the_mark_of_a_copy_names_its_project() {
    let Some(world) = World::new("marked") else {
        return;
    };
    let from = world.read();
    let (text, to) = world.moved(&from, Some("lake"));
    let project = world.between((&from, &to), &text);
    let elsewhere = ProjectMove {
        root: Path::new("/elsewhere"),
        ..project
    };
    let marks = [project.mark(), elsewhere.mark()];
    assert_ne!(marks[0], marks[1]);
    for mark in marks {
        assert!(mark.starts_with("mergus: a copy not in use"), "{mark}");
    }
}
