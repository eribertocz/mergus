//! The loads of a run (MG-REQ-0754): raw first and alone, whatever its models are
//! (MG-REQ-0756), and whether it is complete then, so that they can be computed.

mod phase;

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::{Diagnostic, Text, text};
use mergus_load::{
    CompleteRaw, Loadable, RawLoads, TableState, Wanted, optional_tables, tables_read,
};
use mergus_ops::{MissingTable, day};
use mergus_plan::StepFailure;
use mergus_ports::Timestamp;
use mergus_project::{Configuration, ReadProject};

use phase::Phase;
pub use phase::{GoesOn, forget_loads};

use crate::compute::{WorkContext, open_loads};
use crate::reported;
use crate::selection::raw_inputs;
use crate::view::prepare_own_store;
use crate::{CycleError, CyclePorts, Executed, Retries, Rows, Run, RunError, RunProgress, Stop};

/// What a run loads.
pub struct Loading<'s> {
    /// The lowercase names the models read the tables by; `None` for every declared one.
    pub wanted: Option<BTreeSet<String>>,
    /// The lowercase names of the tables that load too when they never did (MG-REQ-0757.1).
    pub needed: BTreeSet<String>,
    /// The lowercase names that the models of the project read raw by; `None` when they cannot
    /// be read, and any table counts as read.
    pub read: Option<BTreeSet<String>>,
    /// The tables that the run goes on without (MG-REQ-0755.1), which it does not load.
    pub without: BTreeSet<String>,
    /// Why nothing of a source is read, by its name (MG-REQ-0756.3).
    pub stopped: BTreeMap<String, StepFailure>,
    /// Whether a connection cannot be read, so that raw is not complete whatever loads.
    pub broken: bool,
    /// Whether it goes on with the loads of an earlier run.
    pub goes_on: GoesOn,
    /// Whether an error of a code can pass by itself.
    pub transient: &'s dyn Fn(&str) -> bool,
    /// The code of the catalog that a text is.
    pub known: &'s dyn Fn(&str) -> Option<&'static str>,
}

impl<'s> Loading<'s> {
    /// Every table of the project, each read by a model.
    #[must_use]
    pub fn whole(
        transient: &'s dyn Fn(&str) -> bool,
        known: &'s dyn Fn(&str) -> Option<&'static str>,
    ) -> Self {
        Self {
            wanted: None,
            needed: BTreeSet::new(),
            read: None,
            without: BTreeSet::new(),
            stopped: BTreeMap::new(),
            broken: false,
            goes_on: GoesOn::default(),
            transient,
            known,
        }
    }
}

/// A table that a model reads and that did not load (MG-REQ-0754.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// Its lowercase name, `raw.<table>`.
    pub table: String,
    /// Since when it fails.
    pub failing_since: Timestamp,
    /// When the data that the reports show were loaded; `None` before the first complete raw.
    pub shown: Option<Timestamp>,
}

/// What the loads of a run did.
#[derive(Debug)]
pub struct Loaded {
    /// How they ended the run; `None` when raw is complete and the models can be computed.
    pub ended: Option<Result<Executed, RunError>>,
    /// The rows of `mergus.loads` of them (MG-REQ-1102.2).
    pub rows: Rows,
    /// The lines of the run report.
    pub lines: Vec<Text>,
    /// The error of each table that is missing but the first, which is [`Loaded::ended`], and the
    /// warnings.
    pub diagnostics: Vec<Diagnostic>,
    /// The tables that are missing.
    pub missing: Vec<Missing>,
    /// The raw token of each table that is read in place.
    pub(crate) direct: BTreeMap<String, String>,
}

/// The loads of a run of the project of `view`, in its own store, said to `progress` as they end.
///
/// # Errors
///
/// Stops as [`load_raw`] does, and when they cannot be said.
pub fn run_loads<P: RunProgress>(
    context: &WorkContext<'_>,
    cycle: &Run<'_>,
    (read, every): (&ReadProject, &Configuration),
    loading: &Loading<'_>,
    progress: &mut P,
) -> Result<Loaded, Stop> {
    prepare_own_store(&context.ports, &read.root, every)?;
    let project = Loadable {
        root: &read.root,
        configuration: &read.configuration,
        seeds: &read.seeds.seeds,
    };
    let loaded = load_raw(context, cycle, project, loading)?;
    progress.loaded(&loaded.rows)?;
    for line in &loaded.lines {
        progress.note(line)?;
    }
    Ok(loaded)
}

/// Loads what `loading` says of `project` in the run cycle `cycle`, and records the complete raw
/// that it leaves.
///
/// # Errors
///
/// Stops with why the store cannot be opened or written.
pub fn load_raw(
    context: &WorkContext<'_>,
    cycle: &Run<'_>,
    project: Loadable<'_>,
    loading: &Loading<'_>,
) -> Result<Loaded, Stop> {
    let ports = &context.ports;
    if mergus_load::declared_names(project.configuration, project.seeds).is_empty() {
        // Nothing is loaded, so no store is opened for it.
        return Ok(Loaded::default());
    }
    let place = (ports.files, context.work.as_path());
    let phase = Phase::begin(place, ports.env, ports.clock.now(), loading.goes_on);
    let phase = phase.map_err(CycleError::Port)?;
    let tables = wanted(context, project, loading)?;
    let wanted = Wanted {
        tables: tables.as_ref(),
        since: phase.since,
    };
    let loads = open_loads(context, project, (wanted, loading.stopped.clone()))?;
    let retries = Retries {
        clock: ports.clock,
        random: ports.random,
        transient: loading.transient,
    };
    let extracted = cycle.extract(loads.extractions(), retries);
    let mut loaded = match extracted {
        Err(error) => Loaded::ending(Err(error)),
        Ok(extracted) if extracted.cancelled => Loaded::ending(Ok(Executed::Cancelled)),
        Ok(extracted) => {
            let ended = completed(
                context,
                project,
                (loading, &loads, tables.as_ref()),
                extracted.failed,
            )?;
            phase.end().map_err(CycleError::Port)?;
            ended
        }
    };
    loaded.told(&loads);
    Ok(loaded)
}

/// The names of the tables to load, those that the run does not go on without: the wanted ones,
/// and the needed ones that never loaded. `None` for all of them.
fn wanted(
    context: &WorkContext<'_>,
    project: Loadable<'_>,
    loading: &Loading<'_>,
) -> Result<Option<BTreeSet<String>>, Stop> {
    let (configuration, seeds) = (project.configuration, project.seeds);
    let mut tables = match &loading.wanted {
        None if loading.without.is_empty() => return Ok(None),
        None => mergus_load::declared_names(configuration, seeds),
        Some(wanted) => {
            let mut tables = tables_read(configuration, seeds, wanted);
            let needed = tables_read(configuration, seeds, &loading.needed);
            let needed: BTreeSet<String> = needed.difference(&tables).cloned().collect();
            if !needed.is_empty() {
                let states = crate::compute::states(&context.ports, project, Some(&needed))?.1;
                let loaded = |table: &String| {
                    let state = states.get(table);
                    state.is_some_and(|state| state.loaded_at.is_some())
                };
                tables.extend(needed.into_iter().filter(|table| !loaded(table)));
            }
            tables
        }
    };
    tables.retain(|table| !loading.without.contains(table));
    Ok(Some(tables))
}

/// Ends `loads` of `tables`, of which `failed` did not end well: records the complete raw, or says
/// what is missing. One of no table leaves the last complete raw, which its models read
/// (MG-REQ-0757.2).
fn completed(
    context: &WorkContext<'_>,
    project: Loadable<'_>,
    (loading, loads, tables): (&Loading<'_>, &RawLoads<'_>, Option<&BTreeSet<String>>),
    mut failed: Vec<StepFailure>,
) -> Result<Loaded, Stop> {
    let (configuration, seeds) = (project.configuration, project.seeds);
    let read = match &loading.read {
        Some(read) => tables_read(configuration, seeds, read),
        None => mergus_load::declared_names(configuration, seeds),
    };
    let mut asked: BTreeSet<String> = failed.iter().map(|failure| failure.name.clone()).collect();
    asked.extend(read.iter().chain(&loading.without).cloned());
    let states = loads.states(&asked)?;
    let state = |table: &str| states.get(table).cloned().unwrap_or_default();
    let never = |table: &&String| state(table).loaded_at.is_none();
    if let Some(table) = loading.without.iter().find(never) {
        loads.end(None)?;
        return Err(Diagnostic::of_code("MG-0722", text!("cycle-never-loaded", table)).into());
    }
    let last = loads.last_complete()?;
    let none = tables.is_some_and(BTreeSet::is_empty) && loading.without.is_empty();
    if none && last.is_some() {
        loads.end(None)?;
        return Ok(Loaded::default());
    }
    let optional = optional_tables(configuration);
    let stands = |table: &str| optional.contains(table) && state(table).loaded_at.is_some();
    let (stops, warns): (Vec<_>, Vec<_>) = failed
        .drain(..)
        .partition(|failure| read.contains(&failure.name) && !stands(&failure.name));
    let left = failing(configuration, &read, &states, last.as_ref()).into_iter();
    let left: Vec<&String> = left
        .filter(|table| !stops.iter().any(|failure| failure.name == **table))
        .filter(|table| !loading.without.contains(*table))
        .collect();
    let whole = stops.is_empty() && left.is_empty() && !loading.broken;
    loads.end(whole.then_some((&read, &loading.without)))?;
    let now = context.ports.clock.now();
    let missing = |table: &str| Missing {
        table: table.to_owned(),
        failing_since: state(table).failing_since.unwrap_or(now),
        shown: last.as_ref().map(|last| last.at),
    };
    let mut loaded = Loaded::default();
    let mut errors = Vec::new();
    for failure in stops {
        let missing = missing(&failure.name);
        errors.push(RunError::Extraction(missing.of(failure, now)));
        loaded.missing.push(missing);
    }
    for table in left {
        let missing = missing(table);
        let code = state(table).code;
        errors.push(RunError::Extraction(missing.of(
            StepFailure {
                rule: None,
                name: table.clone(),
                code: code.and_then(|code| (loading.known)(&code)),
                message: text!("cycle-left-failing", table),
            },
            now,
        )));
        loaded.missing.push(missing);
    }
    let mut errors = errors.into_iter();
    loaded.ended = errors.next().map(Err);
    for error in errors {
        loaded.diagnostics.push(error.diagnostic()?);
    }
    for failure in warns {
        let state = state(&failure.name);
        let mut warning = RunError::Extraction(older(failure, &state)).diagnostic()?;
        warning.warning = true;
        loaded.diagnostics.push(warning);
    }
    Ok(loaded)
}

/// The tables of `read` that an earlier run left failing, so that raw lacks them until they load or
/// a person goes on without them: a table that loads alone never makes a mix of two days
/// (MG-REQ-0757.2). One with a schedule of its own is not among them (MG-REQ-0754.1), nor one that
/// is optional, nor one that the `last` complete raw lacks already.
fn failing<'r>(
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

/// The tables that a trigger with a list of its own loads (MG-REQ-0733.8), each by its lowercase
/// name `raw.<table>`.
#[must_use]
pub fn own_schedule(configuration: &Configuration) -> BTreeSet<String> {
    let triggers = configuration.schedule().triggers;
    let named: BTreeSet<String> = triggers
        .into_iter()
        .filter_map(|trigger| trigger.load)
        .flat_map(|load| load.names().unwrap_or_default().to_vec())
        .collect();
    let tables = configuration.loaded_tables().into_iter();
    tables
        .filter(|table| {
            let names = [&table.source, &table.name, &table.raw()].map(|name| name.to_lowercase());
            named
                .iter()
                .any(|name| names.contains(&name.to_lowercase()))
        })
        .map(|table| table.raw().to_lowercase())
        .collect()
}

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

/// `failure` of a table that stops nothing, with the date of the rows that are used.
fn older(failure: StepFailure, state: &TableState) -> StepFailure {
    let Some(loaded_at) = state.loaded_at else {
        return failure;
    };
    StepFailure {
        message: text!(
            "cycle-used-older",
            message = &failure.message,
            table = &failure.name,
            date = day(loaded_at)
        ),
        ..failure
    }
}

impl Missing {
    /// `failure`, with since when the table fails and the date of what the reports show.
    fn of(&self, failure: StepFailure, now: Timestamp) -> StepFailure {
        let days = days_since(self.failing_since, now);
        let message = match self.shown {
            Some(shown) => text!(
                "cycle-missing",
                message = &failure.message,
                table = &self.table,
                days,
                date = day(shown)
            ),
            None => text!(
                "cycle-missing-first",
                message = &failure.message,
                table = &self.table,
                days
            ),
        };
        StepFailure { message, ..failure }
    }
}

/// The whole days from `since` to `now`.
#[must_use]
pub fn days_since(since: Timestamp, now: Timestamp) -> u64 {
    let nanos = (now.unix_nanos() - since.unix_nanos()).max(0);
    u64::try_from(nanos / 86_400_000_000_000).unwrap_or(u64::MAX)
}

impl Default for Loaded {
    fn default() -> Self {
        Self {
            ended: None,
            rows: Rows::new(),
            lines: Vec::new(),
            diagnostics: Vec::new(),
            missing: Vec::new(),
            direct: BTreeMap::new(),
        }
    }
}

impl Loaded {
    /// Loads that ended their run as `ended`.
    fn ending(ended: Result<Executed, RunError>) -> Self {
        Self {
            ended: Some(ended),
            ..Self::default()
        }
    }

    /// Adds what `loads` say of the tables that loaded.
    fn told(&mut self, loads: &RawLoads<'_>) {
        self.rows = loads.committed_loads();
        self.direct = loads.direct_tokens();
        let (lines, late) = reported::loads(&loads.reported());
        self.lines = lines;
        let (passed, held) = reported::detected(&loads.detected());
        self.lines.extend(passed);
        self.diagnostics.extend(held);
        self.diagnostics.extend(late);
    }
}
