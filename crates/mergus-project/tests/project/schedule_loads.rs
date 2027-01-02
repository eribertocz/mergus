//! What a trigger loads (MG-REQ-0733.8), the connections with an error (MG-REQ-0756.3) and the day of a
//! project (MG-REQ-0552.3).

use std::path::Path;

use mergus_ports::FileSystem as _;
use mergus_project::{LayoutError, TriggerLoad, read_loadable};
use mergus_sim::SimFileSystem;

use crate::schedule::{ROOT, read};

#[test]
fn mg_req_0733_8_a_trigger_says_what_it_loads() {
    let of = |load: &str| {
        let project =
            format!("name = \"sales\"\n[[triggers]]\nname = \"a\"\ncron = \"0 6 * * *\"\n{load}\n");
        let triggers = read(&project).unwrap().schedule().triggers;
        triggers[0].load.clone()
    };
    assert_eq!(of(""), None);
    assert_eq!(of("load = \"all\""), Some(TriggerLoad::All));
    // A connection, or a loaded table with its schema or without, whatever its letters.
    let named = ["plain", "raw.items", "Orders"];
    let named = named.map(str::to_owned).to_vec();
    assert_eq!(
        of("load = [\"plain\", \"raw.items\", \"Orders\"]"),
        Some(TriggerLoad::Named(named))
    );
}

/// An error of a connection sets that one apart; one of the project stops all.
#[test]
fn mg_req_0756_3_a_connection_with_an_error_is_set_apart() {
    let files = SimFileSystem::new();
    let root = Path::new(ROOT);
    files.create_dir_all(&root.join("code/sources")).unwrap();
    let write = |path: &str, text: &str| files.write(&root.join(path), text.as_bytes()).unwrap();
    // A trigger that names a table of the connection with the error is not another error.
    write(
        "code/project.toml",
        "name = \"sales\"\n[[triggers]]\nname = \"a\"\ncron = \"0 6 * * *\"\nload = [\"bank\"]\n",
    );
    let of = |table: &str| {
        format!("kind = \"database\"\nconnection = {{ secret = \"erp\" }}\n[tables.{table}]\n")
    };
    write("code/sources/till.toml", &of("sales"));
    write("code/sources/bank.toml", "kind = \"bank\"\n");
    let found = read_loadable(&files, root).unwrap();
    let names = |found: &mergus_project::Loadable| -> Vec<String> {
        let sources = found.configuration.sources.iter();
        sources.map(|source| source.name.clone()).collect()
    };
    assert_eq!(names(&found), ["till"]);
    assert_eq!(found.broken.keys().collect::<Vec<_>>(), ["bank"]);
    assert_eq!(found.broken["bank"][0].path(), "code/sources/bank.toml");

    // Two connections that give one name to a table: the one that repeats it is set apart.
    write("code/sources/bank.toml", &of("rates"));
    write("code/sources/web.toml", &of("sales"));
    let found = read_loadable(&files, root).unwrap();
    assert_eq!(names(&found), ["bank", "till"]);
    assert_eq!(found.broken.keys().collect::<Vec<_>>(), ["web"]);

    write("code/project.toml", "name = 3\n");
    let Err(LayoutError::Invalid(problems)) = read_loadable(&files, root) else {
        panic!("accepted");
    };
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].path(), "code/project.toml");
}

#[test]
fn mg_req_0552_3_a_day_is_that_of_the_project() {
    let at = "2026-12-19T03:00:00Z".parse::<jiff::Timestamp>().unwrap();
    let day = |zone: &str| {
        let project = format!("name = \"sales\"\n[schedule]\ntime_zone = \"{zone}\"\n");
        read(&project)
            .unwrap()
            .schedule()
            .day_of(at.as_nanosecond())
    };
    assert_eq!(day("UTC").as_deref(), Some("2026-12-19"));
    assert_eq!(day("America/Lima").as_deref(), Some("2026-12-18"));
    assert_eq!(day("Asia/Tokyo").as_deref(), Some("2026-12-19"));
    let schedule = read("name = \"sales\"\n").unwrap().schedule();
    assert_eq!(schedule.day_of(i128::MAX), None);
}
