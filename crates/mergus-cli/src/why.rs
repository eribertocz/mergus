//! `mergus why <model> [--env <env>]` (MG-REQ-0740): the last decision about one model (ran,
//! skipped, failed or waiting) and the facts behind it: its freshness, the loads of the raw
//! tables it reads, and the inputs that changed. It reads the current manifest, the run
//! reports, `ops.runs`, `ops.steps`, the load registry and the schedule state, and works with
//! no scheduler running.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use mergus_catalog::rfc3339;
use mergus_contracts::ValidDocument;
use mergus_contracts::generated::mergus_why_v1::Source;
use mergus_ops::{FreshnessFacts, NewestRun, OpsSettings, RawTable, freshness_facts, newest_run};
use mergus_ports::real::RealClock;
use mergus_project::{Configuration, closest_name, read_configuration};
use mergus_runtime::{
    CatalogSecrets, FreshTable, Judged, ReadPorts, ReadProject, ScheduleFiles, TriggerCheck,
    WhyFacts, WhyRun, current_manifest, fresh_tables, judge, last_watermarks, raw_tables,
    read_project, why_document,
};
use serde_json::Value;

use crate::args::Invocation;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::exit;
use crate::models::{self, ProjectModel};
use crate::output::Output;
use crate::run::Ports;
use crate::validate::collect;

/// The positional argument: the model.
pub(crate) const MODEL: &str = "model";

/// Runs `why` for `invocation` on the environment of `ports`, which the caller checked is
/// declared (MG-REQ-1206.3): one `mergus_why` document alone with `--json`
/// (MG-REQ-0740.3), one line per fact otherwise.
///
/// # Errors
///
/// Fails with [`CliError::UnknownName`], naming the closest model, for an unknown model, as
/// `explain` does (MG-REQ-1352.3), and when the project, the ops tables or the output cannot
/// be read or written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let name = invocation.value(MODEL).unwrap_or_default();
    let project = match models::read(ports)? {
        Ok(project) => project,
        Err(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
    };
    let model = project.model(name).ok_or_else(|| CliError::UnknownName {
        kind: "model",
        given: name.to_owned(),
        closest: closest_name(name, project.models.iter().map(ProjectModel::name))
            .map(str::to_owned),
    })?;
    let model_inputs: Vec<String> = model
        .inputs
        .iter()
        .filter(|input| project.model(input).is_some())
        .cloned()
        .collect();
    let root = project.root.clone();
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok((exit::SUCCESS, diagnostics));
    };
    let seen = match configuration.for_environment(ports.env) {
        Ok(seen) => seen,
        Err(error) => return Ok((exit::SUCCESS, vec![undeclared(&error)])),
    };
    let settings = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let read = read(ports, &root, &seen, output.run_id());
    let facts = Facts {
        root: &root,
        seen: &seen,
        settings: &settings,
        read: read.as_ref(),
    };
    let document = facts.document(ports, model.name(), &model_inputs)?;
    if output.json() {
        output.hold_document(&document);
    } else {
        output.report(&lines(document.value()))?;
    }
    Ok((exit::SUCCESS, diagnostics))
}

/// Stage 1 of the project, seen by `seen`, for its lineage; `None` when it cannot be read.
fn read(ports: &Ports<'_>, root: &Path, seen: &Configuration, run_id: &str) -> Option<ReadProject> {
    let python = crate::freshness::project_python(ports, root, run_id)
        .ok()
        .flatten();
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: python.as_deref(),
        database: ports.database,
    };
    let mut read = read_project(&read_ports, root).ok()?;
    read.configuration = seen.clone();
    Some(read)
}

/// The table of a model with how fresh it is, when it has `fresh`, and the freshness facts
/// of the environment.
type Freshness = (Option<(FreshTable, Judged)>, FreshnessFacts);

/// The code of an environment that is not declared (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// The diagnostic of an environment that is not declared.
fn undeclared(error: &dyn std::error::Error) -> Diagnostic {
    Diagnostic::of_code(UNDECLARED, error.to_string())
}

/// What the document of a model is made from.
struct Facts<'f> {
    root: &'f Path,
    seen: &'f Configuration,
    settings: &'f OpsSettings,
    read: Option<&'f ReadProject>,
}

impl Facts<'_> {
    /// The `mergus_why` document of `model`, whose inputs that are models are
    /// `model_inputs`: the facts read here, decided and assembled by `mergus-runtime`.
    fn document(
        &self,
        ports: &Ports<'_>,
        model: &str,
        model_inputs: &[String],
    ) -> Result<ValidDocument, CliError> {
        let unreadable = |error: String| CliError::Unreadable(error);
        let files = ScheduleFiles::new(&self.settings.dir, ports.env);
        let state = files
            .read(ports.files)
            .map_err(|error| unreadable(error.to_string()))?;
        let run = match ports.ops_database {
            Some(database) => newest_run(database, ports.files, self.settings, ports.env)
                .map_err(|error| unreadable(error.to_string()))?,
            None => None,
        };
        let report = run.as_ref().and_then(|run| self.report(ports, run));
        let (fresh, freshness) = self.fresh(ports, model)?;
        let facts = WhyFacts {
            environment: ports.env,
            model,
            model_inputs,
            state: state.decisions.get(model),
            run: run.as_ref().map(|run| WhyRun {
                run,
                report: report.as_ref(),
            }),
            fresh: fresh.as_ref().map(|(table, judged)| (table, judged)),
            sources: self.sources(ports, model, &freshness)?,
            data_as_of: self.data_as_of(ports, model),
        };
        why_document(&facts).map_err(CliError::Internal)
    }

    /// The run report of `run`, when it was written.
    fn report(&self, ports: &Ports<'_>, run: &NewestRun) -> Option<Value> {
        let bytes = ports.files.read(&self.settings.report(&run.run_id)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// The freshness facts of the environment, and the table of `model` with how fresh it
    /// is when it has `fresh` (MG-REQ-0740.2).
    fn fresh(&self, ports: &Ports<'_>, model: &str) -> Result<Freshness, CliError> {
        let facts = match ports.ops_database {
            Some(database) => freshness_facts(database, ports.files, self.settings, ports.env)
                .map_err(|error| CliError::Unreadable(error.to_string()))?,
            None => FreshnessFacts::default(),
        };
        let table = self.read.and_then(|read| {
            fresh_tables(read)
                .into_iter()
                .find(|table| table.model == model)
        });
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
    ) -> Result<Vec<Source>, CliError> {
        let Some(read) = self.read else {
            return Ok(Vec::new());
        };
        let raw = raw_tables(read, model);
        let watermarks = self.watermarks(ports, &raw)?;
        Ok(raw
            .into_iter()
            .map(|key| Source {
                loaded_at: facts.last_checked.get(&key).copied().map(rfc3339),
                watermark_after: watermarks.get(&key).cloned(),
                source: key.0,
                table: key.1,
            })
            .collect())
    }

    /// The last `watermark_after` of each of `raw` in the load registry of the ops zone that
    /// the environment's configuration declares.
    fn watermarks(
        &self,
        ports: &Ports<'_>,
        raw: &BTreeSet<RawTable>,
    ) -> Result<BTreeMap<RawTable, String>, CliError> {
        let Some(database) = ports.database else {
            return Ok(BTreeMap::new());
        };
        let secrets = CatalogSecrets {
            environment: ports.environment,
            keychain: ports.keychain,
            // The DuckLake adapter of ops reads its clock only to expire snapshots, which a
            // read never does.
            clock: Arc::new(RealClock::new()),
            witness: ports.witness,
        };
        let reader = TriggerCheck {
            database,
            files: ports.files,
            secrets: &secrets,
            root: self.root,
            configuration: self.seen,
        };
        last_watermarks(&reader, raw).map_err(CliError::Unreadable)
    }

    /// The `data_as_of` of the table of `model` in the current manifest; `None` when the
    /// environment never published or the model has no table in it.
    fn data_as_of(&self, ports: &Ports<'_>, model: &str) -> Option<String> {
        let manifest = current_manifest(ports.files, self.root, self.seen, ports.env)
            .ok()
            .flatten()?;
        let table = self
            .read?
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

/// The human output of the document `value`: one line per fact it has.
fn lines(value: &Value) -> String {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let list = |key: &str| {
        value.get(key).and_then(Value::as_array).map(|items| {
            let items: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            if items.is_empty() {
                "none".to_owned()
            } else {
                items.join(", ")
            }
        })
    };
    let mut lines = vec![format!("model: {}", text("model").unwrap_or_default())];
    let mut push = |label: &str, found: Option<String>| {
        if let Some(found) = found {
            lines.push(format!("{label}: {found}"));
        }
    };
    push(
        "decision",
        Some(text("decision").unwrap_or("none").to_owned()),
    );
    push("run", text("run_id").map(str::to_owned));
    push("reasons", list("reasons"));
    push("changed inputs", list("changed_inputs"));
    push("error", text("error_code").map(str::to_owned));
    push("held by", text("held_by").map(str::to_owned));
    push("due at", text("due_at").map(str::to_owned));
    push("fresh", text("fresh").map(str::to_owned));
    push(
        "age",
        value
            .get("age_seconds")
            .and_then(Value::as_i64)
            .map(|age| format!("{age}s")),
    );
    push("data as of", text("data_as_of").map(str::to_owned));
    lines.extend(source_lines(value));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// One line per raw table of the document `value`.
fn source_lines(value: &Value) -> Vec<String> {
    let sources = value["sources"].as_array().into_iter().flatten();
    sources
        .map(|source| {
            let field = |key: &str| source[key].as_str().unwrap_or("never");
            format!(
                "source {}.{}: loaded at {}, watermark after {}",
                field("source"),
                field("table"),
                field("loaded_at"),
                source["watermark_after"].as_str().unwrap_or("none"),
            )
        })
        .collect()
}
