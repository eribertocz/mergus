//! The state of the schedule of each environment, a row of operations (MG-REQ-0536.2,
//! MG-REQ-0749). Its text is of the scheduler alone.

use mergus_ports::{Clock, Database, FileSystem, SqlValue, sql};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;
use crate::tables::SCHEDULE;

/// The state of the schedule of `environment`; `None` before it has one.
///
/// # Errors
///
/// Fails when operations cannot be opened or read.
pub fn read_schedule(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    environment: &str,
) -> Result<Option<String>, OpsError> {
    match OpsStore::read(database, files, settings)? {
        Some(mut store) => state_of(&mut store, environment),
        None => Ok(None),
    }
}

/// Replaces the state of the schedule of `environment` with the one that `change` makes of it. When
/// two commands change it at once, each one starts from what the other one wrote, so `change` may
/// be called again (MG-REQ-0749.2). A state that `change` could not read is kept as that of the
/// environment `<environment>.broken` (MG-REQ-0749.4).
///
/// # Errors
///
/// Fails when operations cannot be opened, read or written.
pub fn update_schedule(
    (database, files, clock): (&dyn Database, &dyn FileSystem, &dyn Clock),
    settings: &OpsSettings,
    environment: &str,
    change: &mut dyn FnMut(Option<&str>) -> Changed,
) -> Result<(), OpsError> {
    let mut store = OpsStore::open(database, files, settings, clock)?;
    store.transaction(|store| {
        let former = state_of(store, environment)?;
        let changed = change(former.as_deref());
        if let (true, Some(former)) = (changed.broken, former) {
            write(store, &format!("{environment}.broken"), &former)?;
        }
        write(store, environment, &changed.state)
    })
}

/// What a change of the state of a schedule makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    /// The new state.
    pub state: String,
    /// Whether the former state could not be read.
    pub broken: bool,
}

/// The state of `environment`.
fn state_of(store: &mut OpsStore, environment: &str) -> Result<Option<String>, OpsError> {
    let query = sql!("SELECT state FROM schedule WHERE environment = ?");
    let found = store.texts(&query, &[SqlValue::Text(environment.to_owned())])?;
    Ok(found.into_iter().next())
}

/// Writes `state` as the state of `environment`.
fn write(store: &mut OpsStore, environment: &str, state: &str) -> Result<(), OpsError> {
    let schedule = store.table(&SCHEDULE);
    let row = [environment, state].map(|text| SqlValue::Text(text.to_owned()));
    let former = sql!("DELETE FROM {schedule} WHERE environment = ?", schedule);
    store.execute(&former, &row[..1])?;
    let insert = sql!("INSERT INTO {schedule} VALUES (?, ?)", schedule);
    store.execute(&insert, &row).map(|_| ())
}
