//! A store in PostgreSQL: one project alone uses it (MG-REQ-0532.3, MG-REQ-0538.4), and its lock is
//! the one of every computer (MG-REQ-0540.4, MG-REQ-0535.1).

use std::path::PathBuf;

use mergus_cycle::{
    RunLock, SharedLock, check_stores, ended, shared_lock, shared_store, store_alone,
};
use mergus_ports::{Database, DuckLakeCatalog, FileSystem as _, PortError};
use mergus_security::SecretRef;
use mergus_sim::SimEnvironment;

use super::Machine;
use crate::server::{CONNECTION, PASSWORD, Server};

/// A project whose catalog is in PostgreSQL.
const SERVED: &str = "name = \"shop\"\n[warehouse]\ncatalog = { secret = \"lake\" }\n\
                      data = \"<directory>/data\"\n";

const RUN: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

/// A machine with the project [`SERVED`], and its server.
fn served() -> (Machine, Server) {
    let mut machine = Machine::new(&[("code/project.toml", SERVED)]);
    let secret = SecretRef::from_name("lake").unwrap().variable();
    machine.environment = SimEnvironment::new([(secret.as_str(), CONNECTION)], None)
        .with_cache_dir(machine.directory.join("cache"));
    let folder = machine.directory.join("server");
    machine.files.create_dir_all(&folder).unwrap();
    (machine, Server::new(&folder))
}

impl Machine {
    /// The refusals of its stores, whose PostgreSQL is `server`.
    fn refused_by(&self, server: &Server) -> Vec<(String, String)> {
        let found = check_stores(&self.ports(), server, &self.view().unwrap());
        found
            .into_iter()
            .map(|it| (it.code.to_string(), it.message.to_string()))
            .collect()
    }

    /// Its store, when other computers see it.
    fn shared(&self) -> Option<DuckLakeCatalog> {
        let every = self.view().unwrap().every;
        let warehouse = every.warehouse(&self.root());
        shared_store(&self.ports(), &self.root(), &warehouse).unwrap()
    }
}

#[test]
fn mg_req_0532_3_a_server_holds_the_store_of_one_project() {
    let (machine, server) = served();
    if !machine.has_ducklake() {
        return;
    }
    // The first run says whose it is, and the next ones find it.
    assert_eq!(machine.refused_by(&server), []);
    assert_eq!(server.schemas(), ["warehouse"]);
    assert_eq!(machine.refused_by(&server), []);

    // Another project is refused with the same data folder and with one of its own.
    let tills = SERVED.replace("shop", "tills");
    machine.write("code/project.toml", &tills);
    let marker = machine.directory.join("data/mergus-project.json");
    machine.files.remove_file(&marker).unwrap();
    for text in [tills.clone(), tills.replace("/data", "/other")] {
        machine.write("code/project.toml", &text);
        let [(code, told)] = machine.refused_by(&server).try_into().unwrap();
        assert_eq!(code, "MG-0513", "{told}");
        assert!(told.contains("shop") && told.contains("tills"), "{told}");
        assert!(
            told.contains("dbname=lake") && !told.contains(PASSWORD),
            "{told}"
        );
    }
    // One that does not answer is left to the step that opens it.
    server.stop(true);
    assert_eq!(machine.refused_by(&server), []);
}

/// Whether `lock` was taken.
fn taken(lock: Result<Option<SharedLock>, PortError>) -> Option<SharedLock> {
    lock.unwrap()
}

#[test]
fn mg_req_0540_4_a_run_holds_a_lock_that_every_computer_sees() {
    let (machine, server) = served();
    let store = machine.shared().unwrap();
    assert!(ended(&server, &store, RUN));
    let held = taken(shared_lock(&server, &store, RUN)).unwrap();
    assert!(format!("{held:?}").contains("SharedLock"));
    assert!(!ended(&server, &store, RUN));
    assert!(taken(shared_lock(&server, &store, RUN)).is_none());
    // Another run goes on beside it.
    let other = taken(shared_lock(&server, &store, "another run")).unwrap();
    drop(held);
    assert!(ended(&server, &store, RUN));
    drop(other);

    server.stop(true);
    let error = shared_lock(&server, &store, RUN).unwrap_err();
    assert!(!error.to_string().contains(PASSWORD), "{error}");
    assert!(!ended(&server, &store, RUN));

    // A store in SQLite has no lock of this kind.
    let alone = Machine::new(&[("code/project.toml", "name = \"shop\"\n")]);
    assert_eq!(alone.shared(), None);
    let of_sqlite = DuckLakeCatalog {
        metadata: "sqlite:catalog.sqlite".to_owned(),
        ..store
    };
    assert!(taken(shared_lock(&server, &of_sqlite, RUN)).is_none());
}

/// MG-REQ-0535.1: a catalog moves alone: no run is under way, of this computer nor of another, and
/// none begins.
#[test]
fn mg_req_0535_1_a_catalog_moves_when_no_run_is_under_way() {
    let (machine, server) = served();
    let store = machine.shared().unwrap();
    let work: PathBuf = machine.work();
    machine.files.create_dir_all(&work.join("runs")).unwrap();
    let database: Option<&dyn Database> = Some(&server);
    let alone = |database| {
        let ports = (&machine.files as _, machine.clock.as_ref() as _);
        store_alone(ports, &work, database, &store).unwrap()
    };
    let held = alone(database).flatten().unwrap();
    let error = shared_lock(&server, &store, RUN).unwrap_err();
    assert!(matches!(error, PortError::Contended { .. }), "{error}");
    drop(held);
    let run = taken(shared_lock(&server, &store, RUN)).unwrap();
    assert!(alone(database).is_none());
    drop(run);

    // A run of this computer holds its own lock, whatever the store is.
    let run = RunLock::take(&machine.files, &work, RUN).unwrap();
    assert!(alone(None).is_none());
    let file = work.join("runs").join(format!("{RUN}.lock"));
    assert!(machine.files.exists(&file).unwrap());
    run.release().unwrap();
    assert!(!machine.files.exists(&file).unwrap());
    assert!(matches!(alone(None), Some(None)));
    drop(RunLock::take(&machine.files, &work, RUN).unwrap());
    assert!(!machine.files.exists(&file).unwrap());
}
