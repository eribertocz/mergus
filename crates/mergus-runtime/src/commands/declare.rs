//! `mergus declare <table|file>` (MG-REQ-0609), and the declaration that the first load of a table
//! writes (MG-REQ-0609.4).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::generated::mergus_events_v1::CommandResult;
use mergus_contracts::{Diagnostic, Told, text};
use mergus_cycle::{
    CycleError, ProjectView, Stop, attached_source, project_diagnostic, read_loads,
};
use mergus_project::{PROD, ProjectError, Source, called, suggest_table_name};
use mergus_source::SourceCare;
use mergus_upkeep::{Ambiguous, DeclareError, Declaring, Drafted, NOT_DRAFTED};

use crate::commands::args::Invocation;
use crate::commands::confirm::confirm;
use crate::commands::cycle::Ending;
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::halt::Halt;
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::renaming::Store;
use crate::commands::table::{DECLARED, DRY_RUN};
use crate::{Answer, Asked, Outcome};

/// `mergus declare`.
///
/// # Errors
///
/// Halts with why nothing can be drafted: the project cannot be read, it has no such table nor
/// file, the code breaks a rule, or what is not known has to be said by a person (`MG-0664`).
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Ending, Halt> {
    let root = project::find(ports.environment, ports.files)?;
    let given = invocation.value(DECLARED).unwrap_or_default();
    let drafted = drafted(ports, &root, given, output)?;
    let dry_run = invocation.flag(DRY_RUN);
    if !dry_run {
        if drafted.files.iter().any(|file| file.before.is_some()) {
            // MG-REQ-0609.5: a declaration that exists changes only when a person says so.
            let lines = drafted.lines();
            if let Some(stopped) = confirm(ports, invocation, output, PROD, lines.clone())? {
                if !can_ask(ports, output) {
                    let written = false;
                    output.outcome(Outcome::Declared { lines, written })?;
                }
                return Ok(stopped);
            }
        }
        drafted.write(ports.files, &root).map_err(halt)?;
    }
    let written = !dry_run && !drafted.files.is_empty();
    output.set_result(CommandResult {
        declared: Some(drafted.result(written)),
        ..no_result()
    });
    output.outcome(Outcome::Declared {
        lines: drafted.lines(),
        written,
    })?;
    Ok((exit::SUCCESS, Vec::new()))
}

/// The draft of `given`, a table or a file of the project at `root`, with the table that a person says
/// each name that two of them have is.
fn drafted(
    ports: &Ports<'_>,
    root: &Path,
    given: &str,
    output: &mut Output<'_>,
) -> Result<Drafted, Halt> {
    let (read, broken) = read_loads(ports.files, root).map_err(Stop::from)?;
    let broken: Vec<Diagnostic> = broken.values().flatten().map(project_diagnostic).collect();
    if !broken.is_empty() {
        return Err(Halt::Refused(broken));
    }
    let view = ProjectView::of(&ports.cycle(), read).map_err(CycleError::from)?;
    let mut chosen = BTreeMap::new();
    loop {
        let drafted = on_project(ports, root, &view, |declaring, attach| {
            declaring.drafted(given, &chosen, attach)
        });
        match drafted {
            Err(Refusal::Declare(DeclareError::Ambiguous(found))) => {
                let table = asked(ports, &found, output)?;
                let table = table.ok_or_else(|| halt(DeclareError::Ambiguous(found.clone())))?;
                chosen.insert(found.name, table);
            }
            Err(Refusal::Declare(error)) => return Err(halt(error)),
            Err(Refusal::Halt(halt)) => return Err(halt),
            Ok(drafted) => return Ok(drafted),
        }
    }
}

/// Whether somebody can confirm a change.
fn can_ask(ports: &Ports<'_>, output: &Output<'_>) -> bool {
    !output.json() && ports.who_answers(Asked::Confirmation).is_some()
}

/// The table that a person says a name of the code of a model is; `None` when nobody can answer, or
/// the answer is none of them.
fn asked(
    ports: &Ports<'_>,
    found: &Ambiguous,
    output: &mut Output<'_>,
) -> Result<Option<String>, Halt> {
    let person = ports.who_answers(Asked::Choice).filter(|_| !output.json());
    let Some(person) = person else {
        return Ok(None);
    };
    let (name, tables) = (&found.name, found.list());
    output.ask(&text!("runtime-declare-which", name, tables))?;
    match person.answer(Asked::Choice, &ports.cancel) {
        Answer::Cancelled => Err(Halt::Cancelled),
        Answer::Nothing => Ok(None),
        Answer::Text(typed) => {
            let tables = found.tables.iter().map(String::as_str);
            Ok(called(typed.trim(), tables).map(str::to_owned))
        }
    }
}

/// Writes the declaration of each loaded table of `view` that a model reads and that has none, and says
/// it (MG-REQ-0609.4). Returns whether it wrote one.
///
/// # Errors
///
/// Halts when the project or its store cannot be read, and when a file cannot be written.
pub(crate) fn of_loaded(
    ports: &Ports<'_>,
    view: &ProjectView,
    output: &mut Output<'_>,
) -> Result<bool, Halt> {
    let root = view.read.root.clone();
    let drafted = on_project(ports, &root, view, |declaring, attach| {
        declaring.loaded(attach)
    });
    let drafted = drafted.map_err(|refusal| match refusal {
        Refusal::Declare(error) => halt(error),
        Refusal::Halt(halt) => halt,
    })?;
    for file in &drafted.files {
        let (table, path) = (&file.table, &file.path);
        output.progress(&text!("runtime-declared-by-load", table, path))?;
    }
    for line in &drafted.left {
        output.progress(line)?;
    }
    Ok(!drafted.files.is_empty())
}

/// Why nothing was drafted.
enum Refusal {
    /// What is asked cannot be drafted.
    Declare(DeclareError),
    /// The project cannot be worked on.
    Halt(Halt),
}

/// Does `work` on the declarations of the project of `view` at `root`.
fn on_project(
    ports: &Ports<'_>,
    root: &Path,
    view: &ProjectView,
    work: impl FnOnce(&Declaring<'_>, &mut mergus_load::Attach<'_>) -> Result<Drafted, DeclareError>,
) -> Result<Drafted, Refusal> {
    let refused = |error: CommandError| Refusal::Halt(error.into());
    let cycle = ports.cycle();
    let database = ports.database.ok_or(CycleError::NoDatabase);
    let database = database.map_err(|error| refused(error.into()))?;
    let store = Store::of(ports, root, &view.read.configuration).map_err(refused)?;
    let current = ports.environment.current_dir();
    let current = current.map_err(|error| refused(CommandError::Unreadable(error.text())))?;
    let declaring = Declaring {
        files: ports.files,
        parser: ports.sql_parser,
        database,
        store: store.as_ref(),
        root,
        current,
        configuration: &view.read.configuration,
        seeds: &view.read.seeds.seeds,
        environment: ports.env,
    };
    let mut attach = |source: &Source, care: &SourceCare| {
        attached_source((&cycle, database), root, source, care)
    };
    work(&declaring, &mut attach).map_err(Refusal::Declare)
}

/// How the command halts on `error`.
fn halt(error: DeclareError) -> Halt {
    let said = error.text();
    match error {
        DeclareError::Unknown { .. }
        | DeclareError::Ambiguous(_)
        | DeclareError::NotDrafted { .. } => {
            Halt::Refused(vec![Diagnostic::of_code(NOT_DRAFTED, said)])
        }
        DeclareError::Invalid(faults) => {
            let faults = faults.into_iter().map(ProjectError::Pauta);
            Halt::Refused(faults.map(|it| project_diagnostic(&it)).collect())
        }
        DeclareError::Load(error) => Stop::from(error).into(),
        DeclareError::NotAName { name } => CommandError::InvalidName {
            kind: "model",
            suggestion: suggest_table_name(&name),
            name,
        }
        .into(),
        DeclareError::Taken { name, path } => CommandError::NameTaken { name, path }.into(),
        DeclareError::Exists { path } => CommandError::FileExists { path }.into(),
        DeclareError::Unwritable { path, why } => {
            CommandError::Unwritable { path, message: why }.into()
        }
        DeclareError::Port(error) => CommandError::Port(error).into(),
        DeclareError::NoFile { .. } | DeclareError::Unreadable(_) => {
            CommandError::Unreadable(said).into()
        }
    }
}
