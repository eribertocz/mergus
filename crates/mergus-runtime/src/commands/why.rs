//! `mergus why <model> [--env <env>]` (MG-REQ-0740): the last decision about one model (ran,
//! skipped, failed or waiting) and the facts behind it: its freshness, the loads of the raw
//! tables it reads, and the inputs that changed. It reads the current manifest, the run
//! reports, `ops.runs`, `ops.steps`, the load registry and the schedule state, and works with
//! no scheduler running.

use std::collections::{BTreeMap, BTreeSet};

use crate::Outcome;
use mergus_catalog::rfc3339;
use mergus_contracts::ValidDocument;
use mergus_contracts::generated::mergus_why_v1::Source;
use mergus_cycle::{ProjectView, named_model};
use mergus_load::{TriggerCheck, last_watermarks};
use mergus_ops::{FreshnessFacts, NewestRun, OpsSettings, RawTable, freshness_facts, newest_run};
use mergus_project::ReadProject;
use mergus_publish::{FreshTable, Judged, Lineage, current_manifest, fresh_tables, judge};
use mergus_schedule::{ScheduleFiles, WhyFacts, WhyRun, why_document};
use serde_json::Value;

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Whole};
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::table::MODEL;
use mergus_contracts::Diagnostic;

/// Runs `why` for `invocation` on the environment of `ports`, which the caller checked is
/// declared (MG-REQ-1206.3): one `mergus_why` document alone with `--json`
/// (MG-REQ-0740.3), one line per fact otherwise.
///
/// # Errors
///
/// Halts with the closest model for an unknown model, as
/// `explain` does (MG-REQ-1352.3), and when the project, the ops tables or the output cannot
/// be read or written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let name = invocation.value(MODEL).unwrap_or_default();
    let Whole {
        view: ProjectView { read, every },
        warnings,
    } = models::read(ports, output.run_id())?;
    let model = named_model(&read, name)?;
    let settings = OpsSettings::of_project(&read.root, Some(&every.project.value));
    let facts = Facts {
        settings: &settings,
        read: &read,
    };
    let document = facts.document(ports, name, &model.inputs)?;
    output.outcome(Outcome::Document(document))?;
    Ok(warnings)
}

/// The table of a model with how fresh it is, when it has `fresh`, and the freshness facts
/// of the environment.
type Freshness = (Option<(FreshTable, Judged)>, FreshnessFacts);

/// What the document of a model is made from.
struct Facts<'f> {
    settings: &'f OpsSettings,
    /// The project, as its environment sees it.
    read: &'f ReadProject,
}

impl Facts<'_> {
    /// The `mergus_why` document of `model`, whose inputs are `inputs`: the facts read here, decided and assembled by `mergus-cycle`.
    fn document(
        &self,
        ports: &Ports<'_>,
        model: &str,
        inputs: &[String],
    ) -> Result<ValidDocument, CommandError> {
        let unreadable = |error: String| CommandError::Unreadable(error);
        let files = ScheduleFiles::new(&self.settings.dir, ports.env);
        let state = files
            .read(ports.files)
            .map_err(|error| unreadable(error.to_string()))?;
        let run = match ports.ops_waiting() {
            Some(database) => newest_run(&database, ports.files, self.settings, ports.env, model)
                .map_err(|error| unreadable(error.to_string()))?,
            None => None,
        };
        let report = run.as_ref().and_then(|run| self.report(ports, run));
        let (fresh, freshness) = self.fresh(ports, model)?;
        let facts = WhyFacts {
            environment: ports.env,
            model,
            inputs,
            state: state.decisions.get(model),
            run: run.as_ref().map(|run| WhyRun {
                run,
                report: report.as_ref(),
            }),
            fresh: fresh.as_ref().map(|(table, judged)| (table, judged)),
            sources: self.sources(ports, model, &freshness)?,
            data_as_of: self.data_as_of(ports, model),
        };
        why_document(&facts).map_err(CommandError::Internal)
    }

    /// The run report of `run`, when it was written.
    fn report(&self, ports: &Ports<'_>, run: &NewestRun) -> Option<Value> {
        let bytes = ports.files.read(&self.settings.report(&run.run_id)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// The freshness facts of the environment, and the table of `model` with how fresh it
    /// is when it has `fresh` (MG-REQ-0740.2).
    fn fresh(&self, ports: &Ports<'_>, model: &str) -> Result<Freshness, CommandError> {
        let facts = match ports.ops_waiting() {
            Some(database) => freshness_facts(&database, ports.files, self.settings, ports.env)
                .map_err(|error| CommandError::Unreadable(error.to_string()))?,
            None => FreshnessFacts::default(),
        };
        let mut tables = fresh_tables(self.read).into_iter();
        let table = tables.find(|table| table.model == model);
        let judged = table.map(|table| {
            let judged = judge(&table, &facts, ports.clock.now());
            (table, judged)
        });
        Ok((judged, facts))
    }

    /// Each raw table `model` reads, with the start of its last checked load in `facts` and
    /// its last `watermark_after` (MG-REQ-0740.2).
    fn sources(
        &self,
        ports: &Ports<'_>,
        model: &str,
        facts: &FreshnessFacts,
    ) -> Result<Vec<Source>, CommandError> {
        let raw = Lineage::new(self.read).raw(model);
        let watermarks = self.watermarks(ports, &raw)?;
        Ok(raw
            .iter()
            .map(|key| Source {
                loaded_at: facts.last_checked.get(key).copied().map(rfc3339),
                watermark_after: watermarks.get(key).cloned(),
                source: key.0.clone(),
                table: key.1.clone(),
            })
            .collect())
    }

    /// The last `watermark_after` of each of `raw` in the load registry of the ops zone that
    /// the environment's configuration declares.
    fn watermarks(
        &self,
        ports: &Ports<'_>,
        raw: &BTreeSet<RawTable>,
    ) -> Result<BTreeMap<RawTable, String>, CommandError> {
        let Some(database) = ports.database else {
            return Ok(BTreeMap::new());
        };
        let secrets = ports.cycle().catalog_secrets();
        let reader = TriggerCheck {
            database,
            files: ports.files,
            secrets: &secrets,
            root: &self.read.root,
            configuration: &self.read.configuration,
        };
        last_watermarks(&reader, raw).map_err(CommandError::Unreadable)
    }

    /// The `data_as_of` of the table of `model` in the current manifest; `None` when the
    /// environment never published or the model has no table in it.
    fn data_as_of(&self, ports: &Ports<'_>, model: &str) -> Option<String> {
        let manifest = {
            let (root, configuration) = (&self.read.root, &self.read.configuration);
            current_manifest(ports.files, root, configuration, ports.env).ok()
        }
        .flatten()?;
        let table = self
            .read
            .layout
            .models
            .iter()
            .find(|found| found.name == model)?
            .published_name()?;
        manifest
            .tables
            .iter()
            .find(|found| found.name == table)?
            .freshness
            .data_as_of
            .clone()
    }
}
