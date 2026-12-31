//! What raw lacks to be complete (MG-REQ-0754.3).

use std::collections::{BTreeMap, BTreeSet};

use mergus_load::{CompleteRaw, Loadable, TableState, optional_tables, own_schedule, tables_read};
use mergus_ops::MissingTable;
use mergus_ports::Timestamp;
use mergus_project::{Configuration, ReadProject};

use crate::selection::raw_inputs;
use crate::{CyclePorts, Stop};

/// How raw is now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawNow {
    /// When the raw that the reports show was complete; `None` before the first one.
    pub completed_at: Option<Timestamp>,
    /// The tables that it lacks to be complete.
    pub missing: Vec<MissingTable>,
}

/// How raw of the project `read` is now, for who asks (MG-REQ-0754.3).
///
/// # Errors
///
/// Stops with why the store cannot be read.
pub fn raw_now(ports: &CyclePorts<'_>, read: &ReadProject) -> Result<RawNow, Stop> {
    let (configuration, seeds) = (&read.configuration, &read.seeds.seeds);
    let models = read.models.iter().map(|model| &model.options.name);
    let names = tables_read(configuration, seeds, &raw_inputs(read, models));
    if names.is_empty() {
        return Ok(RawNow::default());
    }
    let project = Loadable {
        root: &read.root,
        configuration,
        seeds,
    };
    let (last, states) = crate::compute::states(ports, project, Some(&names))?;
    let missing = failing(configuration, &names, &states, last.as_ref());
    let missing = missing.into_iter().filter_map(|table| {
        let state = states.get(table)?;
        Some(MissingTable {
            table: table.clone(),
            failing_since: state.failing_since?,
            code: state.code.clone(),
        })
    });
    Ok(RawNow {
        completed_at: last.as_ref().map(|last| last.at),
        missing: missing.collect(),
    })
}

/// The tables of `read` that an earlier run left failing, so that raw lacks them until they load or
/// a person goes on without them: a table that loads alone never makes a mix of two days
/// (MG-REQ-0757.2). One with a schedule of its own is not among them (MG-REQ-0754.1), nor one that
/// is optional, nor one that the `last` complete raw lacks already.
pub(super) fn failing<'r>(
    configuration: &Configuration,
    read: &'r BTreeSet<String>,
    states: &BTreeMap<String, TableState>,
    last: Option<&CompleteRaw>,
) -> Vec<&'r String> {
    let served: BTreeSet<String> = &optional_tables(configuration) | &own_schedule(configuration);
    let accepted = |table: &String, state: &TableState| {
        let older = last.into_iter().flat_map(|last| &last.older);
        let mut of_table = older.filter(|older| older.table == *table);
        of_table.any(|older| Some(older.loaded_at) == state.loaded_at)
    };
    let left = read.iter().filter(|table| {
        states.get(*table).is_some_and(|state| {
            let served = served.contains(*table) && state.loaded_at.is_some();
            state.failing_since.is_some() && !served && !accepted(table, state)
        })
    });
    left.collect()
}

/// The whole days from `since` to `now`.
#[must_use]
pub fn days_since(since: Timestamp, now: Timestamp) -> u64 {
    let nanos = (now.unix_nanos() - since.unix_nanos()).max(0);
    u64::try_from(nanos / 86_400_000_000_000).unwrap_or(u64::MAX)
}
