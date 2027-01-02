//! Operations in PostgreSQL (MG-REQ-0532.3, MG-REQ-0536), and the state of the schedule that each
//! kind of operations keeps (MG-REQ-0749).

use std::path::Path;
use std::sync::Arc;

use mergus_ops::{
    Changed, OpsError, OpsPlace, OpsSettings, OpsStore, append_audit, audit_log, read_schedule,
    update_schedule,
};
use mergus_ports::{Database, FileSystem as _, PortError, quote_qualified, sql};
use mergus_security::{SecretString, line_hash};
use serde_json::{Value, json};

use crate::audit::entry;
use crate::common::{FILES, clock, database, settings, strings, temp_root};
use crate::server::{CONNECTION, PASSWORD, Server};

const SECRET: &str = "{ secret = \"lake\" }";

/// The settings of the project at `root` whose operations are in PostgreSQL.
fn served(root: &Path) -> OpsSettings {
    let place = OpsPlace::Postgres {
        connection: Arc::new(SecretString::from(CONNECTION)),
        name: SECRET.to_owned(),
    };
    OpsSettings::new(place, root.join("work"), None)
}

/// A server without a schema, and settings that use it.
fn server(name: &str) -> (Server, OpsSettings) {
    let root = temp_root(name);
    FILES.create_dir_all(&root).unwrap();
    (Server::new(&root), served(&root))
}

/// Appends the audit entry of `action`.
fn append(server: &Server, settings: &OpsSettings, action: &str) -> Result<(), OpsError> {
    let entry = entry(action, None, None);
    append_audit((server, &FILES, &clock()), settings, &entry, None).map(|_| ())
}

/// Makes the operations of `server` those of the state version 1.
fn age(server: &Server, settings: &OpsSettings) {
    let contract = quote_qualified(&["operations", "operations", "contract"]);
    let older = sql!(
        "UPDATE {contract} SET version = '1' WHERE contract = 'state_version'",
        contract
    );
    let mut store = OpsStore::open(server, &FILES, settings, &clock()).unwrap();
    store.execute(&older, &[]).unwrap();
}

#[test]
fn mg_req_0536_operations_of_a_server_are_read_and_written() {
    let (server, settings) = server("served");
    // Reading makes nothing.
    let read = || OpsStore::read(&server, &FILES, &settings).unwrap();
    assert!(read().is_none());
    assert!(server.schemas().is_empty());
    append(&server, &settings, "run").unwrap();
    append(&server, &settings, "backfill").unwrap();
    assert_eq!(server.schemas(), ["operations"]);
    let text = audit_log(&server, &FILES, &settings).unwrap();
    assert_eq!(text.lines().count(), 2);
    let versions = sql!("SELECT count(*) FROM contract");
    assert_eq!(strings(&mut read().unwrap(), &versions), ["2"]);
}

/// MG-REQ-0536.4: the schema of another state version is kept beside the new one.
#[test]
fn mg_req_0536_4_a_former_schema_is_kept_apart() {
    let (server, settings) = server("served-apart");
    let mut last = String::new();
    for kept in ["", "_2", "_3"] {
        append(&server, &settings, "run").unwrap();
        let former = audit_log(&server, &FILES, &settings).unwrap();
        former.lines().last().unwrap().clone_into(&mut last);
        age(&server, &settings);
        assert!(
            OpsStore::read(&server, &FILES, &settings)
                .unwrap()
                .is_none()
        );
        append(&server, &settings, "backfill").unwrap();
        let name = format!("operations_before_1{kept}");
        assert!(server.schemas().contains(&name), "{:?}", server.schemas());
        let text = audit_log(&server, &FILES, &settings).unwrap();
        let first: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(first["action"], "operations_replaced");
        assert_eq!(first["former_state_version"], json!(1));
        assert_eq!(first["former_last_line"], line_hash(&last).as_str());
    }
    assert_eq!(server.schemas().len(), 4);
}

/// A schema that the user of the connection cannot rename stays, and the command says so.
#[test]
fn mg_req_0536_4_a_schema_that_cannot_be_renamed_stays() {
    let (server, settings) = server("served-refused");
    append(&server, &settings, "run").unwrap();
    age(&server, &settings);
    server.refuse("ALTER SCHEMA");
    let error = append(&server, &settings, "backfill").unwrap_err();
    assert!(error.to_string().contains("permission denied"), "{error}");
    assert_eq!(server.schemas(), ["operations"]);
}

/// MG-REQ-0536.5: what meets another writer is done again, any other failure is not, and one that
/// lasts is told by the reference of the secret (MG-REQ-1002).
#[test]
fn mg_req_0536_5_a_writer_of_a_server_is_tried_again() {
    let (server, settings) = server("served-contended");
    append(&server, &settings, "run").unwrap();
    server.contend("COMMIT", 3);
    append(&server, &settings, "backfill").unwrap();
    let lines = |server| {
        audit_log(server, &FILES, &settings)
            .unwrap()
            .lines()
            .count()
    };
    assert_eq!(lines(&server), 2);

    let mut store = OpsStore::open(&server, &FILES, &settings, &clock()).unwrap();
    let mut tried = 0;
    let full = || PortError::Refused {
        said: "the disk is full".to_owned(),
        line: None,
    };
    let failed = store.transaction(|_| -> Result<(), OpsError> {
        tried += 1;
        Err(OpsError::Database {
            name: "it".to_owned(),
            source: full(),
        })
    });
    assert!(failed.is_err());
    assert_eq!(tried, 1);
    drop(store);

    server.contend("COMMIT", 1000);
    let error = append(&server, &settings, "restore").unwrap_err();
    let met = matches!(&error, OpsError::Database { name, source: PortError::Contended { .. } }
        if name == SECRET);
    assert!(met, "{error}");
    server.contend("COMMIT", 0);
    assert_eq!(lines(&server), 2);
}

/// MG-REQ-1002: a server that does not answer is told by the reference of its secret.
#[test]
fn mg_req_1002_a_server_that_does_not_answer_is_told_by_its_secret() {
    let (server, settings) = server("served-down");
    append(&server, &settings, "run").unwrap();
    server.stop(true);
    for error in [
        append(&server, &settings, "run").unwrap_err(),
        audit_log(&server, &FILES, &settings).unwrap_err(),
    ] {
        let told = format!("{error} {error:?}");
        assert!(error.to_string().contains(SECRET), "{told}");
        assert!(!told.contains(PASSWORD), "{told}");
        let said = "did not open it with this connection";
        assert!(error.to_string().contains(said), "{told}");
    }
}

/// MG-REQ-0749: the state of each environment is one row, and one that cannot be read is kept.
#[test]
fn mg_req_0749_the_state_of_a_schedule_is_one_row() {
    let root = temp_root("schedule-row");
    let (server, there) = server("schedule-served");
    let here = settings(&root);
    let local = database();
    let kinds: [(&dyn Database, &OpsSettings); 2] = [(&local, &here), (&server, &there)];
    for (database, settings) in kinds {
        let read = |environment| read_schedule(database, &FILES, settings, environment).unwrap();
        assert_eq!(read("prod"), None);
        let write = |environment, state: &str, broken| {
            let mut former = None;
            let mut change = |found: Option<&str>| {
                former = found.map(str::to_owned);
                Changed {
                    state: state.to_owned(),
                    broken,
                }
            };
            let ports = (database, &FILES as _, &clock() as _);
            update_schedule(ports, settings, environment, &mut change).unwrap();
            former
        };
        assert_eq!(write("prod", "one", false), None);
        assert_eq!(write("staging", "other", true), None);
        assert_eq!(write("prod", "two", false), Some("one".to_owned()));
        assert_eq!(read("prod.broken"), None);
        assert_eq!(write("prod", "three", true), Some("two".to_owned()));
        assert_eq!(read("prod"), Some("three".to_owned()));
        assert_eq!(read("prod.broken"), Some("two".to_owned()));
        assert_eq!(read("staging"), Some("other".to_owned()));
        assert_eq!(read("staging.broken"), None);
    }
}

/// MG-REQ-1002: only the failure of a server, which can hold its connection, loses its text.
#[test]
fn mg_req_1002_the_failure_of_a_file_keeps_its_text() {
    let root = temp_root("served-file");
    let server = Server::new(&root);
    server.refuse("TYPE sqlite");
    let error = append(&server, &settings(&root), "run").unwrap_err();
    assert!(error.to_string().contains("permission denied"), "{error}");
}
