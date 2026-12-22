//! `mergus plan [<selection>]` (MG-REQ-0746): writes the plan of the selected models to
//! `.mergus/plans/<plan_id>.json` and executes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Planned, SourceImpact, Step as EventStep,
};
use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason};
use mergus_plan::{Plan, PlanError, PlanModel, PlanRequest, RefreshError, StoredTable};
use mergus_ports::{FileSystem, PortError};
use mergus_project::{Configuration, PROD, Source, read_configuration, read_layout};
use mergus_runtime::{
    prod_manifest, raw_off_sources, raw_retention, reused_definitions, show_retention,
};
use mergus_source::{ImpactUnknown, SourceCare, TableImpact, declared_tables, source_impact};

use crate::args::Invocation;
use crate::care::attach;
use crate::commands::{Command, EXCLUDE, MAX_PARALLEL, SELECTION};
use crate::diagnostic::{Diagnostic, Location};
use crate::error::CliError;
use crate::execution::stored;
use crate::inputs::{extracted_first, last_tokens, raw_summary};
use crate::models::{self, Project};
use crate::output::{Output, no_result};
use crate::pii;
use crate::run::Ports;
use crate::selection::select;
use crate::settings::max_parallel;
use crate::time::run_start;
use crate::validate::{collect, whole_project};

/// The folder of the plans, relative to the project root.
const PLANS: &str = ".mergus/plans";

/// A plan made, with what it was made from.
pub(crate) struct Made {
    pub(crate) plan: Plan,
    project: Project,
    configuration: Configuration,
    /// The warnings found while reading the configuration.
    diagnostics: Vec<Diagnostic>,
}

/// Plans the models `invocation` selects, writes the plan unless a file of that name exists,
/// then reports `plan_ready` and the steps. Returns the diagnostics of the project when it is
/// not valid.
///
/// # Errors
///
/// Fails when the project cannot be read, the selection or a setting is invalid, the plan
/// cannot be made, or its file cannot be written.
pub(crate) fn plan(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let Made {
        plan,
        project,
        configuration,
        mut diagnostics,
    } = match make(ports, invocation, output.run_id())? {
        Ok(made) => made,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let relative = write(ports.files, &project.root, &plan)?;
    output.plan_ready(steps(&plan))?;
    let mut text = summary(&plan, &relative);
    text.push_str(&raw_summary(&configuration));
    let (impacts, warnings) = all_impacts(ports, &project.root, &configuration);
    text.extend(impacts.iter().map(|impact| format!("{impact}\n")));
    diagnostics.extend(warnings);
    // `promote --dry-run` plans too, and has no result of its own (MG-REQ-0265.1).
    if invocation.command == Command::Plan {
        output.set_result(planned(&plan, relative, &configuration, &impacts));
    }
    output.report(&text)?;
    Ok(diagnostics)
}

/// Makes the plan of the models `invocation` selects, writing nothing; or returns the
/// diagnostics that stop it.
///
/// # Errors
///
/// Fails when the project cannot be read, the selection or a setting is invalid, or the plan
/// cannot be made.
pub(crate) fn make(
    ports: &Ports<'_>,
    invocation: &Invocation,
    run_id: &str,
) -> Result<Result<Made, Vec<Diagnostic>>, CliError> {
    let project = match models::read(ports)? {
        Ok(project) => project,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(
        read_configuration(ports.files, &project.root),
        &mut diagnostics,
    )?
    else {
        return Ok(Err(diagnostics));
    };
    let mut request = plan_request(ports, invocation, &project)?;
    // MG-REQ-0687, MG-REQ-0689: the `.py` models, read as `validate` does.
    whole_project(ports, &project.root, run_id, &mut diagnostics);
    if diagnostics.iter().any(|found| !found.warning) {
        return Ok(Err(diagnostics));
    }
    match reuse(ports, &project.root, &configuration)? {
        Ok(reuse) => request.reuse = reuse,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    }
    // MG-REQ-0711.2: nothing is extracted; the raw tokens are those of the last loads.
    match last_tokens(ports, &project, &configuration)? {
        Ok(tokens) => request.versions = tokens,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    }
    match stored_tables(ports, &project, &configuration)? {
        Ok(stored) => request.stored = stored,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    }
    let planned = planned_models(&project);
    let plan = match mergus_plan::plan(&planned, &request) {
        Ok(plan) => plan,
        Err(PlanError::Refresh(errors)) => return Ok(Err(refresh_diagnostics(&project, &errors))),
        Err(error) => return Err(CliError::Internal(error.to_string())),
    };
    let sources = &configuration.sources;
    if let Err(found) = pii::of_project(ports.sql_parser, &project, sources)? {
        return Ok(Err(found));
    }
    Ok(Ok(Made {
        plan,
        project,
        configuration,
        diagnostics,
    }))
}

/// The definitions an environment other than `prod` reuses from the current `prod` manifest
/// of the project at `root` (MG-REQ-1203.1); none for `prod`, or when `prod` has never
/// published. The diagnostics are those of the `MG-1203` failure, or of the layout.
///
/// # Errors
///
/// Fails when the layout cannot be read.
fn reuse(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Result<Result<BTreeMap<String, String>, Vec<Diagnostic>>, CliError> {
    if ports.env == PROD {
        return Ok(Ok(BTreeMap::new()));
    }
    let prod = match prod_manifest(ports.files, root, configuration) {
        Ok(Some(prod)) => prod,
        Ok(None) => return Ok(Ok(BTreeMap::new())),
        Err(error) => {
            let diagnostic = Diagnostic::of_code(error.code(), error.to_string());
            return Ok(Err(vec![diagnostic]));
        }
    };
    let mut diagnostics = Vec::new();
    Ok(
        match collect(read_layout(ports.files, root), &mut diagnostics)? {
            Some(layout) => Ok(reused_definitions(&layout, &prod)),
            None => Err(diagnostics),
        },
    )
}

/// The intermediates of `project` its raw store holds, by table (MG-REQ-0526.3): only read, so
/// none is marked as used.
///
/// # Errors
///
/// Fails when the environment is not declared.
fn stored_tables(
    ports: &Ports<'_>,
    project: &Project,
    configuration: &Configuration,
) -> Result<Result<BTreeMap<String, StoredTable>, Diagnostic>, CliError> {
    let Some(database) = ports.database else {
        return Ok(Ok(BTreeMap::new()));
    };
    let seen = configuration
        .for_environment(ports.env)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    let options = project.models.iter().map(|model| &model.options);
    let store = match stored::open((ports, database), (&project.root, &seen), options)? {
        Ok(store) => store,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    match store.map(|store| store.stored()).transpose() {
        Ok(found) => Ok(Ok(found.unwrap_or_default())),
        Err(failure) => stored::of_failure(failure).map(Err),
    }
}

/// The plan request of `invocation` for `project`: its selection, `max_parallel` and the
/// run's start.
///
/// # Errors
///
/// Fails when the selection or a setting is invalid, or the clock cannot be read.
fn plan_request(
    ports: &Ports<'_>,
    invocation: &Invocation,
    project: &Project,
) -> Result<PlanRequest, CliError> {
    let selected = select(
        project,
        &invocation.values(SELECTION),
        invocation.value(EXCLUDE),
    )?;
    let flag = invocation
        .value(MAX_PARALLEL)
        .map(|value| (MAX_PARALLEL, value));
    let setting = max_parallel(flag, ports.environment, ports.files)?;
    let names: BTreeSet<String> = selected.into_keys().collect();
    let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ports.env, names);
    request.max_parallel = setting.value;
    request.run_start = Some(run_start(ports.clock)?);
    Ok(request)
}

/// One coded diagnostic per refresh error, in their order, located at the file of its model
/// (MG-REQ-0654.1, MG-REQ-0657.2, MG-REQ-0661.1).
pub(crate) fn refresh_diagnostics(project: &Project, errors: &[RefreshError]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let mut diagnostic = Diagnostic::of_code(error.code(), error.to_string());
            diagnostic.location = project
                .models
                .iter()
                .find(|model| model.options.name == error.model())
                .map(|model| Location {
                    file: model.options.path.clone(),
                    line: None,
                    column: None,
                });
            diagnostic
        })
        .collect()
}

/// The models of `project` as `mergus-plan` plans them.
fn planned_models(project: &Project) -> Vec<PlanModel> {
    project
        .models
        .iter()
        .map(|model| {
            PlanModel::from_project(
                &model.options,
                &model.identifier,
                &model.definition_code,
                &model.inputs,
            )
            .with_tests(&model.tests)
        })
        .collect()
}

/// What reading each table of each source of `configuration` costs the source (MG-REQ-0432),
/// and the warnings of the sources that could not be reached or read (MG-REQ-0432.2).
fn all_impacts(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
) -> (Vec<TableImpact>, Vec<Diagnostic>) {
    let (mut found, mut warnings) = (Vec::new(), Vec::new());
    for source in &configuration.sources {
        let (impacts, warning) = impacts(ports, root, source);
        found.extend(impacts);
        warnings.extend(warning);
    }
    (found, warnings)
}

/// What `mergus plan` prints about `plan`, written at `file`, as data (MG-REQ-0265.3).
fn planned(
    plan: &Plan,
    file: String,
    configuration: &Configuration,
    impacts: &[TableImpact],
) -> CommandResult {
    let impacts = impacts.iter().map(|impact| SourceImpact {
        source: impact.source_name.clone(),
        table: impact.table.clone(),
        text: impact.to_string(),
        estimated_rows: impact
            .estimated_rows
            .map(|rows| i64::try_from(rows).unwrap_or(i64::MAX)),
        index: impact.index.clone(),
    });
    let raw_off = raw_off_sources(configuration);
    let planned = Planned {
        plan_id: plan.plan_id().to_string(),
        file,
        impacts: impacts.collect(),
        numbered: plan.numbered().iter().map(ToString::to_string).collect(),
        raw_off: raw_off.into_iter().map(str::to_owned).collect(),
        raw_retention: raw_retention(configuration).map(show_retention),
    };
    CommandResult {
        plan: Some(planned),
        ..no_result()
    }
}

/// What reading each table of `source` costs it (MG-REQ-0432). A source that cannot be
/// attached, or whose catalog cannot be read, shows `unknown` and gives the `MG-0409`
/// warning with the reason; `plan` fails for none (MG-REQ-0432.2). A `connect` or `live`
/// source is read by no extraction, and a source without tables has none to show: neither
/// is attached.
fn impacts(
    ports: &Ports<'_>,
    root: &Path,
    source: &Source,
) -> (Vec<TableImpact>, Option<Diagnostic>) {
    let mode = source.file.value.get("mode").and_then(|mode| mode.as_str());
    if mode.is_some_and(|mode| mode != "copy") || declared_tables(source).is_empty() {
        return (Vec::new(), None);
    }
    let care = SourceCare::of(source, ports.env);
    let (mut attached, mut reason) = match attach(ports, root, source, &care) {
        Ok(attached) => (attached, None),
        Err(diagnostic) => (
            None,
            Some(format!("{} {}", diagnostic.code, diagnostic.message)),
        ),
    };
    let known = source_impact(attached.as_mut(), source, &care);
    if let Some(attached) = &mut attached {
        // Only the estimates are wanted; the detach is a best effort.
        attached.connection.detach(&attached.alias).ok();
    }
    let impacts = known.unwrap_or_else(|error| {
        reason = Some(error.to_string());
        source_impact(None, source, &care).unwrap_or_default()
    });
    let warning = reason.map(|reason| {
        let unknown = ImpactUnknown {
            source_name: source.name.clone(),
            reason,
        };
        Diagnostic::warning_of_code(unknown.code(), unknown.to_string())
    });
    (impacts, warning)
}

/// Writes `plan` to `.mergus/plans/<plan_id>.json` under `root`, unless a file of that name
/// exists, and returns that path relative to `root`.
fn write(files: &dyn FileSystem, root: &Path, plan: &Plan) -> Result<String, CliError> {
    let relative = format!("{PLANS}/{}.json", plan.plan_id());
    let path = root.join(&relative);
    let unwritable = |error: PortError| CliError::Unwritable {
        path: relative.clone(),
        message: error.to_string(),
    };
    if !files.exists(&path).map_err(unwritable)? {
        files
            .create_dir_all(&root.join(PLANS))
            .map_err(unwritable)?;
        files.write(&path, &plan.bytes()).map_err(unwritable)?;
    }
    Ok(relative)
}

/// The steps of `plan` as the `plan_ready` event carries them.
pub(crate) fn steps(plan: &Plan) -> Vec<EventStep> {
    plan.document()
        .steps
        .iter()
        .map(|step| EventStep {
            model: step.model.clone(),
            action: action(step.action).to_owned(),
            reason: reason(step.reason).to_owned(),
        })
        .collect()
}

/// What `mergus plan` prints for a person: the file written, one line per step, one per step
/// whose sources a run extracts first (MG-REQ-0711.2), then each stale model left out with the
/// selector that includes it (MG-REQ-0717), then each column stored under a numbered name
/// (MG-REQ-0639.4).
fn summary(plan: &Plan, relative: &str) -> String {
    let mut text = format!("plan {}: {relative}\n", plan.plan_id());
    for step in &plan.document().steps {
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            text,
            "{} {} ({})",
            action(step.action),
            step.model,
            reason(step.reason)
        );
    }
    text.push_str(&extracted_first(plan));
    for stale in &plan.document().stale_upstream {
        let _ = writeln!(
            text,
            "stale upstream: {}; include it with `{}`",
            stale.model, stale.include
        );
    }
    for numbered in plan.numbered() {
        let _ = writeln!(text, "{numbered}");
    }
    text
}

fn action(action: StepAction) -> &'static str {
    match action {
        StepAction::Compute => "compute",
        StepAction::Skip => "skip",
    }
}

fn reason(reason: StepReason) -> &'static str {
    match reason {
        StepReason::NoResult => "no_result",
        StepReason::ResultAvailable => "result_available",
    }
}
