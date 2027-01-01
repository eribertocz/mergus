//! `mergus load [<table|connection>...]` (MG-REQ-0756.2): the loads of raw, alone. It needs no
//! valid model, and is what a run whose models have errors does before it says them
//! (MG-REQ-0756.1).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_events_v1::{CommandResult, Loaded as LoadedTables};
use mergus_cycle::{
    CycleError, Executed, GoesOn, Loading, ProjectView, Stop, project_diagnostic, read_loads,
    run_loads,
};
use mergus_load::{declared_names, tables_of, tables_read};
use mergus_project::ProjectError;

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::cycle::Ending;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::run::{Hold, Progress};
use crate::commands::table::{DRY_RUN, LOADED, SELECTION};
use crate::commands::{declare, exit, lease, loads, models, project};

/// The part of a project that its loads read.
struct Source {
    /// The project, without its models.
    view: ProjectView,
    /// What is wrong in each connection that cannot be read, by its name, and in the seeds, by an
    /// empty one.
    broken: BTreeMap<String, Vec<ProjectError>>,
    /// How the whole project loads.
    loading: Loading<'static>,
}

/// `mergus load`.
///
/// # Errors
///
/// Halts with why nothing can be loaded: the project cannot be found, `project.toml` has an error,
/// a name is not one of the project, or another command writes.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Ending, Halt> {
    let mut source = read(ports)?;
    let words = invocation.values(LOADED);
    let mut broken: Vec<&ProjectError> = Vec::new();
    if words.is_empty() {
        broken.extend(source.broken.values().flatten());
    } else {
        let (tables, connections) = named(&source, &words)?;
        broken.extend(
            connections
                .iter()
                .filter_map(|it| source.broken.get(it))
                .flatten(),
        );
        source.loading.wanted = Some(tables);
        source.loading.goes_on = GoesOn::Never;
    }
    source.loading.broken = !source.broken.is_empty();
    let mut problems: Vec<Diagnostic> = broken.into_iter().map(project_diagnostic).collect();
    let tables = to_load(&source);
    let dry_run = invocation.flag(DRY_RUN);
    let told = |dry_run| LoadedTables {
        tables: tables.iter().cloned().collect(),
        dry_run,
    };
    if dry_run {
        said(output, told(true))?;
        return Ok((exit::SUCCESS, problems));
    }
    let ((code, found), _) = loaded(ports, invocation, &source, output)?;
    if code == exit::SUCCESS && found.iter().all(|diagnostic| diagnostic.warning) {
        said(output, told(false))?;
    }
    problems.extend(found);
    Ok((code, problems))
}

/// Loads raw for the run of `invocation`, whose models have the errors `problems`: every table, or
/// those of the connections its selection names (MG-REQ-0756.1). Returns how it ended, with what it
/// found besides `problems`, and whether it wrote the declaration of a table, which can be what the
/// models lacked (MG-REQ-0609.4).
///
/// # Errors
///
/// Halts with `problems` alone when nothing can be loaded either.
pub(crate) fn before_errors(
    ports: &Ports<'_>,
    invocation: &Invocation,
    problems: &[Diagnostic],
    output: &mut Output<'_>,
) -> Result<(Ending, bool), Halt> {
    let mut source = match read(ports) {
        Ok(source) => source,
        Err(Halt::Refused(_)) => return Err(problems.to_vec().into()),
        Err(halt) => return Err(halt),
    };
    source.loading.broken = !source.broken.is_empty();
    let words = invocation.values(SELECTION);
    if !words.is_empty() {
        // What a model comes from is not known, and what loads a connection is.
        let connections = words.iter().filter_map(|word| {
            let name = word.trim_matches('+').strip_prefix("source:")?;
            Some(name.to_owned())
        });
        source.loading.wanted = Some(tables_of(
            &source.view.read.configuration,
            &connections.collect(),
        ));
    }
    if to_load(&source).is_empty() {
        return Err(problems.to_vec().into());
    }
    let ((code, found), declared) = match loaded(ports, invocation, &source, output) {
        Ok(ended) => ended,
        Err(Halt::Refused(found)) => ((exit::SUCCESS, found), false),
        Err(halt) => return Err(halt),
    };
    let new = found.into_iter().filter(|found| !problems.contains(found));
    Ok(((code, new.collect()), declared))
}

/// Says which tables were loaded, or would be.
fn said(output: &mut Output<'_>, tables: LoadedTables) -> Result<(), CommandError> {
    output.set_result(CommandResult {
        loaded: Some(tables.clone()),
        ..no_result()
    });
    output.outcome(Outcome::Loaded(tables))
}

/// Reads the part that loads read of the project found from the current directory; its models too,
/// when they have no error, for what they read.
fn read(ports: &Ports<'_>) -> Result<Source, Halt> {
    let root = project::find(ports.environment, ports.files)?;
    let (read, broken) = read_loads(ports.files, &root).map_err(Stop::from)?;
    let view = ProjectView::of(&ports.cycle(), read).map_err(CycleError::from)?;
    let whole = match models::read_with(ports, &root, None) {
        Ok(whole) => Some(whole.read),
        Err(Halt::Refused(_)) => None,
        Err(halt) => return Err(halt),
    };
    let loading = loads::whole(whole.as_ref());
    Ok(Source {
        view,
        broken,
        loading,
    })
}

/// The tables that `words` name, by their lowercase names, and the connections.
fn named(
    source: &Source,
    words: &[&str],
) -> Result<(BTreeSet<String>, BTreeSet<String>), CycleError> {
    let read = &source.view.read;
    let (configuration, seeds) = (&read.configuration, &read.seeds.seeds);
    let of_project = configuration.sources.iter().map(|source| &source.name);
    let names: BTreeSet<&String> = of_project.chain(source.broken.keys()).collect();
    let (mut tables, mut connections) = (BTreeSet::new(), BTreeSet::new());
    for word in words {
        if names.iter().any(|name| name == word) {
            connections.insert((*word).to_owned());
        } else {
            let mut found = loads::table((configuration, seeds), word);
            if let Err(CycleError::UnknownName { closest, .. }) = &mut found {
                let declared = declared_names(configuration, seeds);
                let known = declared.iter().map(String::as_str);
                let known = known.chain(names.iter().map(|name| name.as_str()));
                *closest = mergus_project::closest_name(word, known).map(str::to_owned);
            }
            tables.insert(found?);
        }
    }
    tables.extend(tables_of(configuration, &connections));
    Ok((tables, connections))
}

/// The lowercase names of the tables that `source` loads.
fn to_load(source: &Source) -> BTreeSet<String> {
    let read = &source.view.read;
    let (configuration, seeds) = (&read.configuration, &read.seeds.seeds);
    match &source.loading.wanted {
        Some(wanted) => tables_read(configuration, seeds, wanted),
        None => declared_names(configuration, seeds),
    }
}

/// Loads what `source` says as the command of `invocation`, and writes the declaration of each table
/// that a model reads and that has none: whether it wrote one.
fn loaded(
    ports: &Ports<'_>,
    invocation: &Invocation,
    source: &Source,
    output: &mut Output<'_>,
) -> Result<(Ending, bool), Halt> {
    let view = &source.view;
    let warehouse = view.read.configuration.warehouse(&view.read.root);
    let database = ports.cycle().needed_database()?;
    let work = ports
        .cycle()
        .work(&view.read.root, &view.read.configuration)?;
    let hold = Hold::take(
        ports,
        invocation,
        (view, database, &work),
        Some(&warehouse),
        output,
    )?;
    let (ended, lease) = hold.working(ports, None, |context, cycle, held| {
        lease::renewing(held, || {
            let progress = &mut Progress::new(output, &view.read);
            run_loads(
                context,
                cycle,
                (&view.read, &view.every),
                &source.loading,
                progress,
            )
            .map_err(Halt::from)
        })
    });
    if let Some(lease) = lease {
        output.keep_lease(warehouse, lease);
    }
    let ended = ended?;
    let mut diagnostics = Vec::new();
    let code = match ended.ended {
        Some(Ok(Executed::Cancelled)) => exit::CANCELLED,
        Some(Err(error)) => {
            diagnostics.push(error.diagnostic()?);
            output.loads_failed(&ended.missing);
            exit::SUCCESS
        }
        Some(Ok(Executed::Finished { .. })) | None => exit::SUCCESS,
    };
    diagnostics.extend(ended.diagnostics);
    let declared = code == exit::SUCCESS && declare::of_loaded(ports, view, output)?;
    Ok(((code, diagnostics), declared))
}
