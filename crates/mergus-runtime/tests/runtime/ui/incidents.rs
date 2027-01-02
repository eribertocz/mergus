//! The incidents that `mergus ui` tells (MG-REQ-1432.1), read from a database that a test moves.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_ops::{OpsPlace, OpsSettings, OpsStore};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealRandom};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Environment as _, FileSystem as _, PortError,
    Random as _, SqlValue, sql,
};
use mergus_sim::SimOperations;
use serde_json::json;

use super::machine::{Machine, ROOT};

/// The incidents of a project, in operations that are really there.
pub struct Incidents {
    operations: SimOperations,
    folder: PathBuf,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// Whether another process holds it.
    busy: bool,
    opened: usize,
}

impl Default for Incidents {
    fn default() -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("incidents-{:016x}", RealRandom::new().next_u64()));
        RealFileSystem.create_dir_all(&folder).unwrap();
        let cache = RealEnvironment.cache_dir().unwrap_or_default();
        let database = Box::new(RealDatabase::new(&cache));
        Self {
            operations: SimOperations::in_file(database, &folder.join("operations.sqlite")),
            folder,
            held: Mutex::default(),
        }
    }
}

impl Drop for Incidents {
    fn drop(&mut self) {
        let _ = RealFileSystem.remove_dir_all(&self.folder);
    }
}

impl Database for Incidents {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let mut held = self.held.lock().unwrap();
        held.opened += 1;
        if held.busy {
            return Err(PortError::Conflict("another process has it".to_owned()));
        }
        drop(held);
        self.operations.connect(location)
    }
}

/// What the test knows of the incidents of `machine`.
fn held(machine: &Machine) -> std::sync::MutexGuard<'_, Held> {
    machine.incidents.as_ref().unwrap().held.lock().unwrap()
}

/// A process writes the incident `id`, and the file `file` of operations grows.
fn moves(machine: &Machine, id: &str, state: &str, file: &str) {
    let place = OpsPlace::in_project(Path::new(ROOT));
    let settings = OpsSettings::new(place, PathBuf::from("/none"), None);
    let operations = &machine.incidents.as_ref().unwrap().operations;
    let clock = RealClock::new();
    let mut store = OpsStore::open(operations, &*machine.files, &settings, &clock).unwrap();
    let text = |text: &str| SqlValue::Text(text.to_owned());
    let table = store.table(&mergus_ops::tables::INCIDENTS);
    let known = sql!("DELETE FROM {table} WHERE incident_id = ?", table);
    let row = sql!(
        "INSERT INTO {table} (incident_id, run_id, code, cause, affected_tables, state, \
         opened_at) VALUES (?, 'r', 'MG-0713', 'it stopped', '[]', ?, '2026-11-22 23:15:14')",
        table
    );
    store
        .transaction(|store| {
            store.execute(&known, &[text(id)])?;
            store.execute(&row, &[text(id), text(state)])
        })
        .unwrap();
    drop(store);
    let path = Path::new("mergus/operations").join(file);
    let before = machine.files.read(&Path::new(ROOT).join(&path));
    let before = String::from_utf8(before.unwrap_or_default()).unwrap();
    machine.write(&path, &format!("{before}x"));
}

#[test]
fn mg_req_1432_1_the_incidents_that_move_are_told() {
    let mut machine = Machine::new(&[]);
    machine.incidents = Some(Incidents::default());
    moves(&machine, "before", "open", "operations.sqlite");
    machine.ui("ui --no-open", |site| {
        let told = |count: usize| machine.until(|| site.told("incident").len() == count);
        moves(&machine, "one", "open", "operations.sqlite");
        told(1);
        // Written in the log of the database, before the database.
        moves(&machine, "one", "resolved", "operations.sqlite-wal");
        told(2);
        // One that another process holds is read once it is free.
        held(&machine).busy = true;
        let opened = held(&machine).opened;
        moves(&machine, "before", "resolved", "operations.sqlite");
        machine.until(|| held(&machine).opened > opened);
        held(&machine).busy = false;
        told(3);
        // Nothing moves, so nobody opens it.
        machine.write(
            "code/models/new.model.yaml",
            "pauta: 1\nname: intermediate.new\ncode: {duckdb: new.sql}\ncolumns: {id: int32}\n",
        );
        machine.write("code/models/new.sql", "SELECT 1 AS id\n");
        machine.until(|| site.told("project_changed").len() == 1);
        let opened = held(&machine).opened;
        machine.write("code/models/new.sql", "SELECT 10 AS id\n");
        machine.until(|| site.told("project_changed").len() == 2);
        assert_eq!(held(&machine).opened, opened);
        false
    });
    let moved = [("one", "open"), ("one", "resolved"), ("before", "resolved")];
    let expected = moved.map(|(id, state)| json!({ "incident_id": id, "state": state }));
    assert_eq!(machine.site.told("incident"), expected);
}
