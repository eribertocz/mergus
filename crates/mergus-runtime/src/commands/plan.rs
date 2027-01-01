//! `mergus plan [<selection>]` (MG-REQ-0746): writes the plan of the selected models to
//! `plans/<plan_id>.json` of the work folder and executes nothing.

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Planned, SourceImpact, Step as EventStep, StepLineage,
};
use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason};
use mergus_contracts::{Diagnostic, Told, text};
use mergus_cycle::{PlannedRun, attach_source, plan_run, warning_diagnostic};
use mergus_load::{raw_off_sources, raw_retention, show_retention};
use mergus_plan::Plan;
use mergus_ports::{FileSystem, PortError};
use mergus_project::{Configuration, Model, ReadProject, Source, Trust};
use mergus_source::{ImpactUnknown, SourceCare, TableImpact, declared_tables, source_impact};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::asked::asked;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Opened};
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::table::Command;

/// The folder of the plans, in the work folder.
const PLANS: &str = "plans";

/// A plan made, with what it was made from.
pub(crate) struct Made {
    pub(crate) planned: PlannedRun,
    /// The project, as the environment of the plan sees it.
    read: ReadProject,
}

/// Plans the models `invocation` selects, writes the plan unless a file of that name exists,
/// then reports `plan_ready` and what it made. Returns the diagnostics of the project when it is
/// not valid.
///
/// # Errors
///
/// Fails when the project cannot be read, the selection or a setting is invalid, the plan
/// cannot be made, or its file cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let Made { planned, read } = match make(ports, invocation, output.run_id()) {
        // MG-REQ-0708: the Python environment a plan may create is stopped by Ctrl-C.
        Err(Halt::Failed(_)) if ports.cancel.is_cancelled() => return Err(Halt::Cancelled),
        made => made?,
    };
    let (plan, configuration) = (&planned.plan, &read.configuration);
    let work = ports.cycle().work(&read.root, configuration)?;
    let written = write(ports.files, &work, plan)?;
    let trust = read.trust();
    output.plan_ready(steps(plan, &trust))?;
    let (impacts, warnings) = all_impacts(ports, &read.root, configuration);
    let mut models = read.layout.models.iter();
    let publishes = models.any(|model| Model::is_published(&model.name));
    if publishes && mergus_publish::without_metrics(ports.files, &read.root) {
        output.progress(&text!("runtime-no-metrics"))?;
    }
    let result = result(plan, written, configuration, &impacts);
    // `promote --dry-run` plans too, and has no result of its own (MG-REQ-0265.1).
    if invocation.command == Command::Plan {
        output.set_result(CommandResult {
            plan: Some(result.clone()),
            ..no_result()
        });
    }
    output.outcome(Outcome::Planned {
        plan: Box::new(result),
        steps: steps(plan, &trust),
        extracted_first: planned.extracted_first,
        stale_upstream: plan.document().stale_upstream.clone(),
        joined: planned.joined,
    })?;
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

/// What `run_finished` says of `plan`, written at `file` (MG-REQ-0265.3).
fn result(
    plan: &Plan,
    file: String,
    configuration: &Configuration,
    impacts: &[TableImpact],
) -> Planned {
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
    Planned {
        plan_id: plan.plan_id().to_string(),
        file,
        impacts: impacts.collect(),
        numbered: Vec::new(),
        raw_off: raw_off.into_iter().map(str::to_owned).collect(),
        raw_retention: raw_retention(configuration).map(show_retention),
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
                Some(text!(
                    "runtime-coded",
                    code = diagnostic.code,
                    message = &diagnostic.message
                )),
            ),
        };
    let known = source_impact(attached.as_mut(), source, &care);
    if let Some(attached) = &mut attached {
        // Only the estimates are wanted; the detach is a best effort.
        attached.connection.detach(&attached.alias).ok();
    }
    let impacts = known.unwrap_or_else(|error| {
        reason = Some(error.text());
        source_impact(None, source, &care).unwrap_or_default()
    });
    let warning = reason.map(|reason| {
        let unknown = ImpactUnknown {
            source_name: source.name.clone(),
            reason,
        };
        Diagnostic::warning_of_code(unknown.code(), unknown.text())
    });
    (impacts, warning)
}

/// Writes `plan` to `plans/<plan_id>.json` of the work folder `work`, unless a file of that name
/// exists, and returns its path.
fn write(files: &dyn FileSystem, work: &Path, plan: &Plan) -> Result<String, CommandError> {
    let folder = work.join(PLANS);
    let path = folder.join(format!("{}.json", plan.plan_id()));
    let shown = path.display().to_string();
    let unwritable = |error: PortError| CommandError::Unwritable {
        path: shown.clone(),
        message: error.text(),
    };
    if !files.exists(&path).map_err(unwritable)? {
        files.create_dir_all(&folder).map_err(unwritable)?;
        files.write(&path, &plan.bytes()).map_err(unwritable)?;
    }
    Ok(shown)
}

/// The steps of `plan` as the `plan_ready` event carries them, with how far the lineage of each
/// can be trusted, as `trust` says (MG-REQ-1129.5).
pub(crate) fn steps(plan: &Plan, trust: &BTreeMap<String, Trust>) -> Vec<EventStep> {
    plan.document()
        .steps
        .iter()
        .map(|step| {
            let trust = trust.get(&step.model);
            EventStep {
                model: step.model.clone(),
                action: action(step.action).to_owned(),
                reason: reason(step.reason).to_owned(),
                lineage: trust.map(|trust| match trust {
                    Trust::Complete => StepLineage::Complete,
                    Trust::Partial(_) => StepLineage::Partial,
                    Trust::None(_) => StepLineage::None,
                }),
                lineage_cause: trust.and_then(Trust::cause).map(ToString::to_string),
            }
        })
        .collect()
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
