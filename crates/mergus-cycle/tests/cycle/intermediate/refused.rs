//! A store that cannot be attached: the failure keeps its kind (MG-REQ-0153), and never
//! DuckDB's text, which can hold the connection of the catalog.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use mergus_plan::{StoredTable, stored_name};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Operation, Place, PortError, PortName,
};

use super::store::Store;

/// What DuckDB could write of the connection.
const SECRET: &str = "password=hunter2";

/// A database that opens no connection.
struct Refusing(PortError);

impl Database for Refusing {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(self.0.clone())
    }
}

/// Each failure of an attach, with a part of the message it gives.
fn failures() -> [(PortError, &'static str); 8] {
    let place = || Place::new(PortName::Database, Operation::Open, SECRET);
    let after = Some(Duration::from_secs(5));
    let connection = SECRET.to_owned();
    [
        (PortError::NotFound(place()), "was not found"),
        (
            PortError::AccessDenied(place().because(SECRET)),
            "was denied",
        ),
        (PortError::StorageFull(place().because(SECRET)), "is full"),
        (
            PortError::Unreachable(place().because(SECRET)),
            "cannot be reached",
        ),
        (
            PortError::Undecodable(place().because(SECRET)),
            "cannot be decoded",
        ),
        (
            PortError::TimedOut {
                place: place(),
                after,
            },
            "within 5s",
        ),
        (place().failed(SECRET), "the connection failed"),
        (
            PortError::OtherEncryption {
                catalog: connection,
                encrypted: true,
            },
            "encrypted",
        ),
    ]
}

#[test]
fn mg_req_0153_a_store_not_attached_keeps_the_kind_of_its_failure() {
    let Some(store) = Store::new() else {
        return;
    };
    let plan = store.plan("prod", &BTreeMap::new());
    let steps = &plan.document().steps;
    let codes = steps
        .iter()
        .find(|step| step.model == "intermediate.codes")
        .unwrap();
    let table = stored_name(
        "intermediate.codes",
        plan.definition("intermediate.codes").unwrap(),
    );
    let row = StoredTable {
        fingerprint: codes.fingerprint.clone(),
        kept: false,
    };
    let stored = BTreeMap::from([(table, row)]);
    let plan = store.plan("prod", &stored);
    for (error, part) in failures() {
        let database = Refusing(error);
        let raw = store.open_on(&database, "prod");
        let wanted = BTreeSet::from(["intermediate.codes".to_owned()]);
        let files = raw.stored_files(&plan, &stored, &wanted, &store.dir);
        let message = files.unwrap_err().message;
        assert!(message.to_string().contains(part), "{part}: {message}");
        assert!(message.to_string().contains("catalog.sqlite"), "{message}");
        assert!(!message.to_string().contains(SECRET), "{message}");
    }
}
