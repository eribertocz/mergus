//! The incidents that `mergus ui` tells (MG-REQ-1432.1), read from a database that a test moves.

use std::path::Path;
use std::sync::Mutex;

use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem as _, PortError, SqlValue, sql,
};
use serde_json::json;

use super::machine::{Machine, ROOT};

/// The incidents of a project, each with its state, in a database that is made when it is opened.
#[derive(Default)]
pub struct Incidents(Mutex<Held>);

#[derive(Default)]
struct Held {
    states: Vec<(String, String)>,
    /// Whether another process holds it.
    busy: bool,
    opened: usize,
}

impl Database for Incidents {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let mut held = self.0.lock().unwrap();
        held.opened += 1;
        if held.busy {
            return Err(PortError::Conflict("another process has it".to_owned()));
        }
        let database = RealDatabase::new(Path::new(env!("CARGO_TARGET_TMPDIR")));
        let mut connection = database.connect(&DatabaseLocation::InMemory)?;
        connection.execute(&sql!("CREATE SCHEMA ops"), &[])?;
        let table = sql!("CREATE TABLE ops.incidents (incident_id VARCHAR, state VARCHAR)");
        connection.execute(&table, &[])?;
        for (id, state) in &held.states {
            let row = [id, state].map(|text| SqlValue::Text(text.clone()));
            connection.execute(&sql!("INSERT INTO ops.incidents VALUES (?, ?)"), &row)?;
        }
        Ok(connection)
    }
}

/// The incidents of `machine`.
fn held(machine: &Machine) -> std::sync::MutexGuard<'_, Held> {
    machine.incidents.as_ref().unwrap().0.lock().unwrap()
}

/// A process writes the incident `id` in the database `file`.
fn moves(machine: &Machine, id: &str, state: &str, file: &str) {
    let mut held = held(machine);
    held.states.retain(|(known, _)| known != id);
    held.states.push((id.to_owned(), state.to_owned()));
    drop(held);
    // The file grows, as every write makes it.
    let path = format!(".mergus/ops/{file}");
    let before = machine.files.read(&Path::new(ROOT).join(&path));
    let text = String::from_utf8(before.unwrap_or_default()).unwrap();
    machine.write(&path, &format!("{text}x"));
}

#[test]
fn mg_req_1432_1_the_incidents_that_move_are_told() {
    let mut machine = Machine::new(&[]);
    machine.incidents = Some(Incidents::default());
    moves(&machine, "before", "open", "ops.duckdb");
    machine.ui("ui --no-open", |site| {
        let told = |count: usize| machine.until(|| site.told("incident").len() == count);
        moves(&machine, "one", "open", "ops.duckdb");
        told(1);
        // Written in the log of the database, before the database.
        moves(&machine, "one", "resolved", "ops.duckdb.wal");
        told(2);
        // One that another process holds is read once it is free.
        held(&machine).busy = true;
        let opened = held(&machine).opened;
        moves(&machine, "before", "resolved", "ops.duckdb");
        machine.until(|| held(&machine).opened > opened);
        held(&machine).busy = false;
        told(3);
        // Nothing moves, so nobody opens it.
        machine.write("models/new.sql", "SELECT 1 AS id\n");
        machine.until(|| site.told("project_changed").len() == 1);
        let opened = held(&machine).opened;
        machine.write("models/new.sql", "SELECT 10 AS id\n");
        machine.until(|| site.told("project_changed").len() == 2);
        assert_eq!(held(&machine).opened, opened);
        false
    });
    let moved = [("one", "open"), ("one", "resolved"), ("before", "resolved")];
    let expected = moved.map(|(id, state)| json!({ "incident_id": id, "state": state }));
    assert_eq!(machine.site.told("incident"), expected);
}
