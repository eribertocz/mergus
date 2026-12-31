//! What a run and `mergus load` load of raw, and how (MG-REQ-0753, MG-REQ-0756, MG-REQ-0757.1).

use mergus_cycle::{Asked, CycleError, GoesOn, Loading, own_schedule, raw_inputs};
use mergus_load::declared_names;
use mergus_ports::RETRIES;
use mergus_project::{Configuration, RAW, ReadProject, Seed};

use crate::commands::args::Invocation;
use crate::commands::table::{RETRIES_LEFT, WITHOUT};
use crate::commands::{catalog, exit, limits};

/// Whether an error of `code` can pass by itself (MG-REQ-0736).
fn transient(code: &str) -> bool {
    catalog::entry(code).is_some_and(|entry| exit::retryable(entry.exit_code) == Some(true))
}

/// The code of the catalog that `code` is.
fn known(code: &str) -> Option<&'static str> {
    catalog::entry(code).map(|entry| entry.code)
}

/// The loads of every table of the project `read`, or of one whose models cannot be read.
pub(crate) fn whole(read: Option<&ReadProject>) -> Loading<'static> {
    let mut loading = Loading::whole(&transient, &known);
    loading.read = read.map(|read| raw_inputs(read, every_model(read)));
    loading
}

/// What the run of `invocation`, which asks `asked` of `read`, loads.
///
/// # Errors
///
/// Fails with [`CycleError::UnknownName`] for a table of `--without` that the project does not
/// have.
pub(crate) fn of_run(
    invocation: &Invocation,
    read: &ReadProject,
    asked: &Asked,
) -> Result<Loading<'static>, CycleError> {
    let (configuration, seeds) = (&read.configuration, &read.seeds.seeds);
    let mut loading = whole(Some(read));
    let scheduled = invocation.value(RETRIES_LEFT).is_some();
    loading.wanted = asked.raw.clone();
    loading.needed = raw_inputs(read, &asked.request.selected);
    let own = own_schedule(configuration);
    if scheduled && loading.wanted.is_none() && !own.is_empty() {
        // MG-REQ-0754.1: those with a schedule of their own load on it.
        let tables = declared_names(configuration, seeds);
        loading.wanted = Some(tables.difference(&own).cloned().collect());
    }
    for given in invocation.values(WITHOUT) {
        loading
            .without
            .insert(table((configuration, seeds), given)?);
    }
    let again = scheduled && limits::retries_of(invocation) < u64::from(RETRIES);
    if again || !loading.without.is_empty() {
        loading.goes_on = GoesOn::Always;
    }
    Ok(loading)
}

/// The names of the models of `read`.
fn every_model(read: &ReadProject) -> impl Iterator<Item = &String> {
    read.models.iter().map(|model| &model.options.name)
}

/// The lowercase name `raw.<table>` of the table that a person names `given`, with its schema or
/// without.
///
/// # Errors
///
/// Fails with [`CycleError::UnknownName`] when the project does not load it.
pub(crate) fn table(
    (configuration, seeds): (&Configuration, &[Seed]),
    given: &str,
) -> Result<String, CycleError> {
    let declared = declared_names(configuration, seeds);
    let name = raw_name(given);
    if declared.contains(&name) {
        return Ok(name);
    }
    Err(CycleError::unknown(
        "table",
        given,
        declared.iter().map(String::as_str),
    ))
}

/// The lowercase name `raw.<table>` that `given` says.
fn raw_name(given: &str) -> String {
    let given = given.to_lowercase();
    match given.split_once('.') {
        Some(_) => given,
        None => format!("{RAW}.{given}"),
    }
}
