//! `mergus plan [<selection>]` (MG-REQ-0746): writes the plan of the selected models to
//! `.mergus/plans/<plan_id>.json` and executes nothing.

use std::fmt::Write as _;
use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Planned, SourceImpact, Step as EventStep,
};
use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason};
use mergus_cycle::{PlannedRun, attach_source, plan_run, warning_diagnostic};
use mergus_load::{raw_off_sources, raw_retention, show_retention};
use mergus_plan::Plan;
use mergus_ports::{FileSystem, PortError};
use mergus_project::{Configuration, ReadProject, Source};
use mergus_source::{ImpactUnknown, SourceCare, TableImpact, declared_tables, source_impact};

use crate::args::Invocation;
use crate::commands::Command;
use crate::error::CliError;
use crate::execution::request::asked;
use crate::halt::Halt;
use crate::models::{self, Opened};
use crate::output::{Output, no_result};
use crate::run::Ports;

/// The folder of the plans, relative to the project root.
const PLANS: &str = ".mergus/plans";

/// A plan made, with what it was made from.
pub(crate) struct Made {
    pub(crate) planned: PlannedRun,
    /// The project, as the environment of the plan sees it.
    read: ReadProject,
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
) -> Result<Vec<Diagnostic>, Halt> {
    let Made { planned, read } = make(ports, invocation, output.run_id())?;
    let (plan, configuration) = (&planned.plan, &read.configuration);
    let relative = write(ports.files, &read.root, plan)?;
    output.plan_ready(steps(plan))?;
    let mut text = summary(&planned, &relative);
    text.extend(planned.joined.iter().map(|line| format!("{line}\n")));
    text.push_str(&raw_summary(configuration));
    let (impacts, warnings) = all_impacts(ports, &read.root, configuration);
    text.extend(impacts.iter().map(|impact| format!("{impact}\n")));
    // `promote --dry-run` plans too, and has no result of its own (MG-REQ-0265.1).
    if invocation.command == Command::Plan {
        output.set_result(result(plan, relative, configuration, &impacts));
    }
    output.report(&text)?;
    // Warnings of a code that is an error in a run: what `diagnostic` returns is that exit code,
    // which is not the one of a plan (MG-REQ-0717.3).
    for warning in &planned.missed {
        output.diagnostic(warning)?;
    }
    let of_files = read.warnings.iter().map(warning_diagnostic);
    Ok(of_files.chain(warnings).collect())
}

/// Makes the plan of the models `invocation` selects, writing nothing.
///
/// # Errors
///
/// Halts with the diagnostics that stop it, and when the project cannot be read, the selection
/// or a setting is invalid, or the plan cannot be made.
pub(crate) fn make(ports: &Ports<'_>, invocation: &Invocation, run_id: &str) -> Result<Made, Halt> {
    // MG-REQ-0681.1: as in a run, the first plan of a Polars step creates its environment.
    let Opened { view, asked, .. } =
        models::open(ports, run_id, |view| asked(ports, invocation, view))?;
    let planned = plan_run(&ports.cycle(), &view, asked)?;
    Ok(Made {
        planned,
        read: view.read,
    })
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
fn result(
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
    let (mut attached, mut reason) =
        match attach_source(&ports.cycle(), ports.database, (root, source, &care)) {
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
fn summary(planned: &PlannedRun, relative: &str) -> String {
    let plan = &planned.plan;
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
    for model in &planned.extracted_first {
        let _ = writeln!(
            text,
            "{model}: a run extracts its sources first and may compute it"
        );
    }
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

/// What `mergus plan` prints about raw for a person: one line per source with
/// `raw = false` (MG-REQ-0517.2), then the retention raw is expired with, when a source keeps
/// raw (MG-REQ-0516.2).
fn raw_summary(configuration: &Configuration) -> String {
    let mut text = String::new();
    for source in raw_off_sources(configuration) {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "source {source}: raw = false");
    }
    if let Some(retention) = raw_retention(configuration) {
        let _ = writeln!(text, "raw retention: {}", show_retention(retention));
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
