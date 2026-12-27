//! MG-REQ-0153: a simulated port fails with the kinds of the real one, and names the operation
//! and the path, host or key.

use std::path::Path;
use std::sync::Arc;

use mergus_contracts::Text;
use mergus_ports::{
    Database, DatabaseLocation, EntryKind, Environment, Extension, FileSystem, HttpRequest,
    HttpResponse, Keychain, Network, ObjectStore, PortError, Process, ProcessCommand,
    SourceConnector, Spawner, SqlParser, Timestamp,
};
use mergus_sim::{
    ClockFaults, DatabaseFaults, FileSystemFaults, NetworkFaults, ObjectStoreFaults, Rate,
    SimClock, SimDatabase, SimEnvironment, SimFileSystem, SimKeychain, SimNetwork, SimObjectStore,
    SimProcess, SimSourceConnector, SimSpawner, SimSqlParser, SourceFaults,
};

/// Checks that `error` has `code` and that its message holds each of `named`.
#[cfg(test)]
#[track_caller]
fn check(error: &PortError, code: Option<&str>, named: &[&str]) {
    assert_eq!(error.code(), code, "{error:?}");
    let message = error.text::<Text, _>().to_string();
    for part in named {
        assert!(message.contains(part), "`{part}` is not in: {message}");
    }
}

#[cfg(test)]
fn clock() -> Arc<SimClock> {
    let start = Timestamp::from_unix_nanos(0);
    Arc::new(SimClock::new(1, start, ClockFaults::default()))
}

/// A file system with the directory `/d` and the file `/d/f`.
#[cfg(test)]
fn files() -> SimFileSystem {
    let files = SimFileSystem::new();
    files.create_dir_all(Path::new("/d")).unwrap();
    files.write(Path::new("/d/f"), b"rows").unwrap();
    files
}

#[test]
fn mg_req_0153_sim_file_system_names_what_is_missing() {
    let files = files();
    let missing = Path::new("/d/none");
    let orphan = Path::new("/none/f");
    let failures = [
        ("read", files.read(missing).unwrap_err()),
        ("read", files.open(missing).err().unwrap()),
        ("list", files.list_dir(missing).unwrap_err()),
        ("describe", files.entry(missing).unwrap_err()),
        ("remove", files.remove_file(missing).unwrap_err()),
        ("remove", files.remove_dir_all(missing).unwrap_err()),
        ("rename", files.rename(missing, missing).unwrap_err()),
        ("flush", files.sync_file(missing).unwrap_err()),
        ("write", files.write(orphan, b"x").unwrap_err()),
        ("write", files.write_new(orphan, b"x").unwrap_err()),
        ("write", files.create(orphan).err().unwrap()),
    ];
    for (operation, failure) in failures {
        let named = format!("the file system cannot {operation}");
        check(&failure, Some("MG-0108"), &[&named, "none"]);
    }
}

#[test]
fn mg_req_0153_sim_file_system_tells_files_from_directories() {
    let files = files();
    let (directory, file) = (Path::new("/d"), Path::new("/d/f"));
    let other = Path::new("/e");
    let failures = [
        (files.write(directory, b"x"), "it is a directory"),
        (files.remove_file(directory), "it is a directory"),
        (files.rename(directory, other), "it is a directory"),
        (files.remove_dir_all(file), "it is a file"),
        (files.create_dir_all(&file.join("g")), "it is a file"),
        (files.rename_dir(file, other), "it is not a directory"),
    ];
    for (result, reason) in failures {
        check(&result.unwrap_err(), None, &[reason]);
    }
    assert!(
        files
            .symlink(Path::new("/d/f"), Path::new("/none/l"))
            .is_err()
    );
    // The root exists, without an entry of its own.
    let root = Path::new("/");
    assert_eq!(files.entry(root).unwrap().kind, EntryKind::Directory);
    assert_eq!(SimFileSystem::new().list_dir(root).unwrap().len(), 0);
    files.remove_file(file).unwrap();
    assert!(!files.exists(file).unwrap());
    files.remove_dir_all(directory).unwrap();
    assert!(!files.exists(directory).unwrap());
}

#[test]
fn mg_req_0153_sim_disks_get_full() {
    let faults = FileSystemFaults {
        full_disk: Rate::ALWAYS,
    };
    let files = SimFileSystem::with_faults(1, faults);
    let path = Path::new("/f");
    for result in [files.write(path, b"x"), files.write_new(path, b"x")] {
        check(&result.unwrap_err(), Some("MG-0106"), &["/f"]);
    }
}

#[test]
fn mg_req_0153_sim_network_hides_the_url() {
    let network = SimNetwork::new(1, NetworkFaults::default(), clock());
    let request = |url: &str| HttpRequest {
        method: "GET".to_owned(),
        url: url.to_owned(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let sent = network
        .http(&request("https://me:hunter2@api.example/hunter3?t=hunter4"))
        .unwrap_err();
    let named = ["the network cannot send a request to", "`api.example`"];
    check(&sent, Some("MG-0104"), &named);
    assert!(!format!("{sent:?} {sent}").contains("hunter"), "{sent}");
    let connected = network.tcp_connect("db.example", 5432).err().unwrap();
    check(&connected, Some("MG-0104"), &["db.example:5432"]);

    let url = "https://api.example/items";
    let response = HttpResponse {
        status: 200,
        headers: Vec::new(),
        body: b"[1,2]".to_vec(),
    };
    network.route(url, response);
    assert_eq!(network.http(&request(url)).unwrap().body, b"[1,2]");
    network.listen("db.example", 5432, Arc::new(|bytes: &[u8]| bytes.to_vec()));
    let mut connection = network.tcp_connect("db.example", 5432).unwrap();
    connection.send(b"ping").unwrap();
    assert_eq!(connection.receive(64).unwrap(), b"ping");
}

#[test]
fn mg_req_0153_sim_object_store_and_source_have_the_kind_of_a_failure() {
    let store = SimObjectStore::new(1, ObjectStoreFaults::default(), clock());
    let named = ["the object store cannot", "data/0"];
    check(&store.get("data/0").unwrap_err(), Some("MG-0108"), &named);
    check(
        &store.delete("data/0").unwrap_err(),
        Some("MG-0108"),
        &named,
    );
    store.put_if("data/0", b"a", None).unwrap();
    assert_eq!(store.get("data/0").unwrap(), b"a");
    assert!(store.put_if("data/0", b"b", None).is_err());
    store.delete("data/0").unwrap();
    assert!(store.get("data/0").is_err());
    let faults = ObjectStoreFaults {
        error: Rate::ALWAYS,
        ..ObjectStoreFaults::default()
    };
    let store = SimObjectStore::new(1, faults, clock());
    check(&store.get("data/0").unwrap_err(), Some("MG-0104"), &named);

    let source = SimSourceConnector::new(1, SourceFaults::default());
    check(
        &source.open("erp").err().unwrap(),
        Some("MG-0108"),
        &["erp"],
    );
    source.register("erp", vec![b"rows".to_vec()], None);
    let mut reader = source.open("erp").unwrap();
    assert_eq!(reader.next_batch().unwrap(), Some(b"rows".to_vec()));
    assert_eq!(reader.next_batch().unwrap(), None);
}

#[test]
fn mg_req_0153_sim_programs_and_entries_are_missing() {
    let command = ProcessCommand {
        program: "duckdb".to_owned(),
        ..ProcessCommand::default()
    };
    let missing = Some("MG-0108");
    let ran = SimProcess::new().run(&command).unwrap_err();
    check(&ran, missing, &["duckdb"]);
    let spawned = SimSpawner::default().spawn(&command).err().unwrap();
    check(
        &spawned,
        missing,
        &["the operating system cannot start", "duckdb"],
    );
    let keychain = SimKeychain::with_entries([("mergus", "token", "hunter2")]);
    keychain.delete("mergus", "token").unwrap();
    let deleted = keychain.delete("mergus", "token").unwrap_err();
    check(&deleted, missing, &["the keychain cannot delete", "token"]);
    let nowhere = SimEnvironment::default().current_dir().unwrap_err();
    check(&nowhere, missing, &["the current directory"]);
    let parser = SimSqlParser::new();
    let parsed = parser.parse("SELECT 1").unwrap_err();
    check(&parsed, missing, &["SELECT 1"]);
    let parsed = parser.parse_select_list("a + 1").unwrap_err();
    check(&parsed, missing, &["a + 1"]);
    parser.record_select_list("a + 1", "{}");
    assert_eq!(parser.parse_select_list("a + 1").unwrap(), "{}");
}

#[test]
fn mg_req_0153_a_sim_database_loads_only_recorded_extensions() {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let missing = connection.load_extension(Extension::DuckLake).unwrap_err();
    let name = Extension::DuckLake.name();
    check(&missing, Some("MG-0108"), &["the database", name]);
    database.record_extension(Extension::DuckLake, "1.0");
    connection.load_extension(Extension::DuckLake).unwrap();
    assert_eq!(connection.loaded_extensions().len(), 1);
}
