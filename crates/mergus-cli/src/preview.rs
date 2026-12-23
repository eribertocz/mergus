//! `mergus preview <model> [--step <name>]` (MG-REQ-0680): a step on all the rows of its inputs.

// size: one command: what it reads, the steps of each language, and their execution

// The steps up to it are planned and executed as models of a run cycle of their own, whose
// results stay apart from the candidates. Nothing is loaded, gated, journaled or published:
// raw is read as the last loads left it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use arrow::datatypes::SchemaRef;
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, PlanError, PlanRequest};
use mergus_ports::{PortError, ResultColumn};
use mergus_project::{
    KnownTables, LayoutError, Model, ModelLanguage, Parameters, Publication, StepHeader,
    WrittenStep, read_configuration, read_sql_steps,
};
use mergus_runtime::{
    Executed, ModelWork, Page, ReadModel, ReadProject, Run, RunError, RunInputs, SqlCatalog,
    StepFailure, StepModels, Work, as_text, column_type, needed_results, plan_project, read_page,
    salted, sharing, take_raw_snapshot,
};

use crate::args::Invocation;
use crate::arrow_types::schema;
use crate::commands::{LIMIT, MODEL, OFFSET, PARAM, STEP};
use crate::diagnostic::Diagnostic;
use crate::environment;
use crate::error::CliError;
use crate::execution::reuse::{Reuse, prod_of};
use crate::execution::{of_run, parameters as run_parameters, stored, with_share};
use crate::exit;
use crate::inputs::{loaded_inputs, raw_tokens};
use crate::limits::count;
use crate::models::{self, Opened, Project};
use crate::numbering::stored_columns;
use crate::output::Output;
use crate::output::preview::{Shown, parameter_value, used_parameters};
use crate::planning::refresh_diagnostics;
use crate::polars::{self, polars_work, python_model};
use crate::project;
use crate::run::Ports;
use crate::selection::unknown;
use crate::time::run_start;
use crate::work::{Context, Described, SqlModel, computed, described, is_raw, work};

/// The code of a `.sql` step the engine cannot prepare (MG-REQ-0604), such as one that reads a
/// raw table that does not exist yet.
const UNPREPARABLE: &str = "MG-0601";

/// Why a preview shows nothing.
enum Stop {
    /// It was cancelled.
    Cancelled,
    /// The project, or a step, has these problems.
    Refused(Vec<Diagnostic>),
    /// The command cannot run.
    Failed(CliError),
}

impl From<CliError> for Stop {
    fn from(error: CliError) -> Self {
        Self::Failed(error)
    }
}

impl From<Diagnostic> for Stop {
    fn from(diagnostic: Diagnostic) -> Self {
        Self::Refused(vec![diagnostic])
    }
}

impl From<RunError> for Stop {
    fn from(error: RunError) -> Self {
        of_run(&error).map_or_else(Self::Failed, Self::from)
    }
}

/// `found`, whose diagnostics stop the preview.
fn valid<T>(found: Result<Result<T, Vec<Diagnostic>>, CliError>) -> Result<T, Stop> {
    found?.map_err(Stop::Refused)
}

/// Shows the step `invocation` names, the last one of its model by default, and returns the
/// exit code the command itself ends with, 7 when cancelled, with its diagnostics.
///
/// # Errors
///
/// Fails when the project cannot be found or read, it has no such model or step, no DuckDB is
/// available, or the rows cannot be reported.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let number = |option| invocation.value(option).and_then(count);
    let rows = (
        number(OFFSET).unwrap_or_default(),
        number(LIMIT).unwrap_or(DEFAULT_LIMIT),
    );
    let name = invocation.value(MODEL).unwrap_or_default();
    let given = invocation.values(PARAM);
    match shown(ports, (name, invocation.value(STEP)), &given, rows, output) {
        Ok(diagnostics) => Ok((exit::SUCCESS, diagnostics)),
        Err(Stop::Cancelled) => Ok((exit::CANCELLED, Vec::new())),
        Err(Stop::Refused(diagnostics)) => Ok((exit::SUCCESS, diagnostics)),
        Err(Stop::Failed(error)) => Err(error),
    }
}

/// The preview `mergus dev` refreshes (MG-REQ-1308): the last step of a model, as `mergus
/// preview <model>` shows it, with the parameters `--param` gave (MG-REQ-0697).
pub(crate) struct LastStep<'a> {
    given: Vec<&'a str>,
}

impl<'a> LastStep<'a> {
    /// The preview of `invocation`.
    pub(crate) fn new(invocation: &'a Invocation) -> Self {
        Self {
            given: invocation.values(PARAM),
        }
    }

    /// What is wrong with a parameter given, so that `dev` fails at its start
    /// (MG-REQ-0697.1); `None` also when the configuration cannot be read, which `dev` shows.
    ///
    /// # Errors
    ///
    /// Fails when the project cannot be found.
    pub(crate) fn refused(&self, ports: &Ports<'_>) -> Result<Option<Diagnostic>, CliError> {
        let root = project::find(ports.environment, ports.files)?;
        let Ok(configuration) = read_configuration(ports.files, &root) else {
            return Ok(None);
        };
        let Ok(seen) = configuration.for_environment(ports.env) else {
            return Ok(None);
        };
        Ok(parameters_with(seen.parameters, &self.given)
            .err()
            .map(|found| *found))
    }
}

impl crate::dev::Preview for LastStep<'_> {
    fn refresh(
        &self,
        ports: &Ports<'_>,
        model: &str,
        output: &mut Output<'_>,
    ) -> Result<Option<Vec<Diagnostic>>, CliError> {
        match shown(
            ports,
            (model, None),
            &self.given,
            (0, DEFAULT_LIMIT),
            output,
        ) {
            Ok(diagnostics) | Err(Stop::Refused(diagnostics)) => Ok(Some(diagnostics)),
            Err(Stop::Cancelled) => Ok(None),
            // The output that cannot be written, or a defect of Mergus: nothing to watch for.
            Err(Stop::Failed(error @ CliError::Internal(_))) => Err(error),
            Err(Stop::Failed(error)) => Ok(Some(vec![Diagnostic::of_cli(&error)])),
        }
    }
}

// size: one command, read in order: its project, its cycle, its step and what it reports
/// Reads the project, computes the step of the model `name` in a cycle of its own and reports
/// its `rows`, how many it skips and how many it shows; returns the warnings.
fn shown(
    ports: &Ports<'_>,
    (name, step): (&str, Option<&str>),
    given: &[&str],
    rows: (u64, u64),
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Stop> {
    let run_id = output.run_id().to_owned();
    let asked = |project: &Project, _: &ReadProject| {
        if project.model(name).is_none() {
            let names = project.models.iter().map(|model| model.name());
            return Err(Stop::from(unknown("model", name, names)));
        }
        Ok(Ok(ports.database.ok_or(CliError::NoDatabase)?))
    };
    let opened = match models::open(ports, &run_id, asked) {
        Err(_) if ports.cancel.is_cancelled() => return Err(Stop::Cancelled),
        opened => opened?,
    };
    let Opened {
        project,
        mut read,
        python,
        asked: database,
    } = opened.map_err(Stop::Refused)?;
    let original = read.configuration.clone();
    read.configuration = environment::seen(ports, &project.root, &original)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    read.configuration.parameters =
        parameters_with(read.configuration.parameters, given).map_err(|found| *found)?;
    let mut request = request(ports, &read)?;
    let prod = prod_of(ports, &read, &original, &mut request).map_err(|found| *found)?;
    let model = read.models.iter().find(|model| model.options.name == name);
    let model = model.ok_or_else(|| CliError::Internal(format!("no model `{name}`")))?;
    let cancel = ports.cancel.clone();
    let cycle = Run::begin_preview(ports.files, &project.root, &run_id, cancel, name)?;
    // MG-REQ-1053.2: DuckDB spills into the private scratch directory, removed with it.
    let spilling = database.spilling_to(cycle.scratch());
    let database = spilling.as_deref().unwrap_or(database);
    let shared = sharing(database).map_err(CliError::Port)?;
    let (database, cycle) = with_share(shared.as_ref(), database, cycle);
    let mut preview = Preview {
        context: Context {
            ports,
            database,
            python: python.as_deref(),
            scratch: cycle.scratch().to_path_buf(),
            parameters: run_parameters(&request),
        },
        cycle: &cycle,
        project: &project,
        read: &read,
        reuse: prod.as_ref().map(|prod| Reuse::new(prod, &read, &original)),
        model,
        request,
    };
    let page = preview.page(step, rows)?;
    output.preview(name, rows.0, &page)?;
    // MG-REQ-0689: the Python functions applied to rows never fail the preview.
    let mut warnings: Vec<Diagnostic> = read.warnings.iter().map(Diagnostic::of_warning).collect();
    drop(preview);
    let nothing = Ok(Executed::Finished {
        rows: BTreeMap::new(),
    });
    for error in &cycle.finish(nothing).warnings {
        let mut warning = of_run(error)?;
        warning.warning = true;
        warnings.push(warning);
    }
    Ok(warnings)
}

/// The code of an invalid command line (MG-REQ-0297).
const INVALID_COMMAND: &str = "MG-1301";

/// `parameters` with the value of each `<name>=<value>` of `given`, the last one of a name
/// (MG-REQ-0697.1).
fn parameters_with(
    mut parameters: Parameters,
    given: &[&str],
) -> Result<Parameters, Box<Diagnostic>> {
    for given in given {
        let Some((name, value)) = given.split_once('=') else {
            let message = format!("`{PARAM}`: `{given}` is not `<name>=<value>`");
            return Err(Box::new(Diagnostic::of_code(INVALID_COMMAND, message)));
        };
        parameters = parameters
            .with_value(name, value)
            .map_err(|error| Box::new(Diagnostic::of_code(error.code(), error.to_string())))?;
    }
    Ok(parameters)
}

/// The rows `--limit` shows when it is not given (MG-REQ-0680.1).
const DEFAULT_LIMIT: u64 = 100;

/// The plan request of a preview of `read`, with the raw tokens of the last loads
/// (MG-REQ-0711.1): nothing is extracted, and no intermediate is stored.
fn request(ports: &Ports<'_>, read: &ReadProject) -> Result<PlanRequest, Stop> {
    let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ports.env, BTreeSet::new());
    request.run_start = Some(run_start(ports.clock)?);
    request.stores = false;
    let place = (read.root.as_path(), &read.configuration);
    let inputs = read.models.iter().flat_map(|model| &model.inputs);
    request.versions = raw_tokens(ports, place, &read.seeds.seeds, inputs)??;
    Ok(request)
}

/// The preview of `model`.
struct Preview<'p> {
    context: Context<'p>,
    cycle: &'p Run<'p>,
    project: &'p Project,
    read: &'p ReadProject,
    reuse: Option<Reuse<'p>>,
    model: &'p ReadModel,
    request: PlanRequest,
}

/// The steps up to the one shown, as models, and the models they read, each with its work.
struct Steps<'w> {
    models: Vec<ReadModel>,
    works: BTreeMap<String, Box<dyn ModelWork + 'w>>,
    raw: Option<SqlCatalog>,
    /// The name of the step shown among `models`, and the one its model gives it.
    target: (String, String),
    /// Its columns as the engine names their types; `None` for a Polars step.
    columns: Option<Vec<ResultColumn>>,
    /// Whether its values are kept as text only, so that no later preview may read them.
    text: bool,
    /// The parameters the steps read, of the project and of the run.
    parameters: BTreeSet<String>,
    /// The names of all the steps of the model.
    names: BTreeSet<String>,
}

impl<'p> Preview<'p> {
    /// The rows from `rows.0`, at most `rows.1`, of the step `step`, the last one by default.
    fn page(&mut self, step: Option<&str>, rows: (u64, u64)) -> Result<Shown, Stop> {
        let steps = if self.model.options.path.ends_with(".py") {
            self.python(step)?
        } else {
            self.sql(step)?
        };
        let (step, columns) = (steps.target.1.clone(), steps.columns.clone());
        let declared = &self.read.configuration.parameters;
        let parameters = used_parameters(&steps.parameters, &self.context.parameters, declared);
        let mut page = self.rows(steps, rows)?;
        for (shown, column) in page.columns.iter_mut().zip(columns.unwrap_or_default()) {
            shown.data_type = column.data_type;
        }
        Ok(Shown {
            step,
            page,
            parameters,
        })
    }

    /// The steps of the `.py` model up to `step`: one child computes them together, so they are
    /// one model whose fingerprint is that of the whole file (MG-REQ-0680.3).
    fn python(&self, step: Option<&str>) -> Result<Steps<'p>, Stop> {
        let name = &self.model.options.name;
        let step = step.unwrap_or(name);
        let python = self.context.python;
        let python = python.ok_or_else(|| CliError::Internal("no Python".to_owned()))?;
        let read = python_model(&self.context, self.read, python, self.model)
            .map_err(|error| CliError::Unreadable(error.to_string()))?;
        let names: BTreeSet<String> = read.steps.iter().map(|step| step.name.clone()).collect();
        if !names.contains(step) {
            return Err(unknown("step", step, names.iter().map(String::as_str)).into());
        }
        let mut model = self.model.clone();
        model.options.name = step.to_owned();
        model.options.publication = Publication::Intermediate;
        model.options.options.clear();
        model.tests.clear();
        let read = polars::steps(&self.context, self.read, &read, Some(step))?;
        let parameters = polars::parameters(&read);
        // The parameters of the steps computed, not of the whole file.
        model.parameters = parameters.iter().cloned().collect();
        let mut salt = self.salt(&model.parameters);
        salt.push(format!("step {step}"));
        let model = salted(model, &salt);
        let Upstream {
            mut models,
            found,
            inputs,
        } = self.upstream(std::slice::from_ref(&model))?;
        let shown = (self.model, Some(step));
        let results = (&found.columns, &found.schemas);
        let mut raw = found.raw;
        let planned = polars_work(&self.context, self.read, shown, results, &inputs, &mut raw);
        let (work, _) = valid(planned)?;
        let mut works = found.models;
        works.insert(step.to_owned(), Box::new(work));
        models.push(model);
        Ok(Steps {
            models,
            works,
            raw,
            target: (step.to_owned(), step.to_owned()),
            columns: None,
            text: false,
            parameters,
            names,
        })
    }

    /// The steps of the `.sql` model up to `step`, each a segment of its own; a step whose
    /// result cannot leave the engine is computed again in each one that reads it.
    fn sql(&self, step: Option<&str>) -> Result<Steps<'p>, Stop> {
        let written = self.written(step)?;
        let names = || written.iter().map(|step| step.name.as_str());
        let target = match step {
            Some(step) => names()
                .position(|name| name == step)
                .ok_or_else(|| unknown("step", step, names()))?,
            None => written.len().saturating_sub(1),
        };
        let parser = self.context.ports.sql_parser;
        let mut split = StepModels::new(self.model, &written, parser).map_err(port)?;
        let mut drafts = Vec::new();
        for position in split.up_to(target) {
            drafts.extend(split.at(position, parser).map_err(port)?);
        }
        let upstream = self.upstream(&drafts)?;
        let mut names: BTreeSet<String> = names().map(str::to_owned).collect();
        names.insert(self.model.options.name.clone());
        let mut steps = Steps {
            models: upstream.models,
            works: upstream.found.models,
            raw: upstream.found.raw,
            target: (String::new(), String::new()),
            columns: None,
            text: false,
            parameters: BTreeSet::new(),
            names,
        };
        let mut from = Read {
            columns: upstream.found.columns,
            schemas: upstream.found.schemas,
            inputs: upstream.inputs,
            macros: self.read.macros.texts(),
        };
        for position in split.up_to(target) {
            let is_last = position + 1 == written.len();
            let place = (position, position == target, is_last);
            let shown = written.get(position).map_or("", |step| step.name.as_str());
            self.add(&mut split, (place, shown), &mut from, &mut steps)?;
        }
        Ok(steps)
    }

    /// Adds to `steps` the step `shown` of `split`, at its position, given whether it is the
    /// one shown and whether it is the last of the model; or holds it in `split` when its
    /// result cannot leave the engine and it is only read.
    fn add(
        &self,
        split: &mut StepModels<'_>,
        ((position, is_target, is_last), shown): ((usize, bool, bool), &str),
        from: &mut Read<'p>,
        steps: &mut Steps<'p>,
    ) -> Result<(), Stop> {
        let parser = self.context.ports.sql_parser;
        let Some(mut model) = split.at(position, parser).map_err(port)? else {
            return Ok(());
        };
        let mut sql = self.described((&model, shown), from, steps)?;
        let types = sql.columns.clone();
        // MG-0101 stays for the result of the model, where a run gives it.
        if !is_last && !types.iter().all(carried) {
            split.hold(position);
            if !is_target {
                return Ok(());
            }
            model = as_text(&model, &types, &carried, parser).map_err(port)?;
            sql = self.described((&model, shown), from, steps)?;
            steps.text = true;
        }
        // The parameters and the macros of the project enter its fingerprint like those of a
        // model (MG-REQ-0696, MG-REQ-0644).
        model.parameters.clone_from(&sql.parameters);
        let model = salted(model, &self.salt(&sql.parameters));
        let given = (&sql, (&from.columns, &from.schemas), from.macros.clone());
        let raw = &mut steps.raw;
        let segment = computed(&self.context, self.read, &model, &from.inputs, given, raw)??;
        let name = model.options.name.clone();
        steps.parameters.extend(sql.parameters);
        steps.works.insert(name.clone(), Box::new(segment));
        steps.models.push(model);
        from.columns.insert(name.clone(), sql.columns);
        if is_target {
            steps.target = (name, shown.to_owned());
            steps.columns = Some(types);
        }
        Ok(())
    }

    /// The step `shown`, as `model`, read against the steps before it, its columns under their
    /// stored names.
    fn described(
        &self,
        (model, shown): (&ReadModel, &str),
        from: &Read<'_>,
        steps: &Steps<'_>,
    ) -> Result<SqlModel, Stop> {
        // The steps before it are read by name, like models.
        let mut layout = self.read.layout.clone();
        layout.models.extend(steps.models.iter().map(|model| Model {
            name: model.options.name.clone(),
            path: model.options.path.clone(),
            language: ModelLanguage::Sql,
            publication: Publication::Intermediate,
        }));
        let options: Vec<_> = self
            .read
            .models
            .iter()
            .map(|it| it.options.clone())
            .collect();
        let known = KnownTables::new(&layout, &self.read.configuration)
            .with_options(&options)
            .with_macros(&self.read.macros);
        let (columns, schemas) = (&from.columns, &from.schemas);
        let found = described(&self.context, &known, self.read, model, columns, schemas)?;
        let mut sql = found.map_err(|found| {
            let named = |mut diagnostic: Diagnostic| {
                diagnostic.message = self.named(shown, &diagnostic.message);
                diagnostic
            };
            Stop::Refused(found.into_iter().map(named).collect())
        })?;
        let name = &model.options.name;
        sql.columns = stored_columns(name, shown, sql.columns, &mut Vec::new());
        Ok(sql)
    }

    /// The steps of the `.sql` model. A model that is not a list of steps, such as one that
    /// starts with `WITH RECURSIVE`, is shown whole when no `step` is asked for.
    fn written(&self, step: Option<&str>) -> Result<Vec<WrittenStep>, Stop> {
        let options = &self.model.options;
        match read_sql_steps(&options.path, &self.model.code) {
            Ok(steps) => Ok(steps),
            Err(_) if step.is_none() => Ok(vec![WrittenStep {
                name: options.name.clone(),
                language: ModelLanguage::Sql,
                title: None,
                text: self.model.code.clone(),
                header: StepHeader::default(),
            }]),
            Err(LayoutError::Invalid(errors)) => Err(Stop::Refused(
                errors.iter().map(Diagnostic::of_project).collect(),
            )),
            Err(error) => Err(CliError::Unreadable(error.to_string()).into()),
        }
    }

    /// `message`, of the step `step` of the model (MG-REQ-0680.2).
    fn named(&self, step: &str, message: &str) -> String {
        let model = &self.model.options.name;
        format!("model `{model}`, step `{step}`: {message}")
    }

    /// The values of the run parameters among `parameters`, which the fingerprint of a model
    /// does not have, and on which the result of a step that reads them depends.
    fn salt(&self, parameters: &[String]) -> Vec<String> {
        let run = &self.context.parameters;
        let values = parameters.iter();
        values
            .filter_map(|name| parameter_value(run, name))
            .collect()
    }

    /// The models `drafts` read, directly or through others, each with its work, and the raw
    /// tables and seeds all of them read.
    fn upstream(&self, drafts: &[ReadModel]) -> Result<Upstream<'p>, Stop> {
        let mut names = BTreeSet::new();
        let mut pending: Vec<&String> = drafts.iter().flat_map(|model| &model.inputs).collect();
        let mut models = Vec::new();
        while let Some(name) = pending.pop() {
            let found = self.read.models.iter().find(|it| it.options.name == *name);
            if let Some(model) = found
                && names.insert(name)
            {
                pending.extend(&model.inputs);
                models.push(model.clone());
            }
        }
        let every = models.iter().chain(drafts).cloned().collect();
        let plan = self.plan(every, &BTreeSet::new())?;
        let inputs = valid(loaded_inputs(&self.context, self.read, &plan))?;
        self.loaded(&plan, &inputs)?;
        let plan = self.plan(models.clone(), &BTreeSet::new())?;
        let found = valid(work(
            &self.context,
            self.read,
            &plan,
            &inputs,
            BTreeMap::new(),
        ))?;
        Ok(Upstream {
            models,
            found,
            inputs,
        })
    }

    /// Fails when a step of `plan` reads a raw table that no load made yet.
    fn loaded(&self, plan: &Plan, inputs: &RunInputs<'_>) -> Result<(), Stop> {
        let mut missing = Vec::new();
        for step in &plan.document().steps {
            let unread = |input: &&String| {
                is_raw(input) && !inputs.columns().contains_key(&input.to_lowercase())
            };
            for input in step.inputs.iter().filter(unread) {
                let reads = if self
                    .read
                    .models
                    .iter()
                    .any(|it| it.options.name == step.model)
                {
                    format!("model `{}`", step.model)
                } else {
                    self.named(&step.model, "it")
                        .trim_end_matches(": it")
                        .to_owned()
                };
                missing.push(Diagnostic::of_code(
                    UNPREPARABLE,
                    format!(
                        "{reads}: `{input}` was never loaded, and a preview loads nothing; run \
                         `mergus run {}` first",
                        self.model.options.name
                    ),
                ));
            }
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(Stop::Refused(missing))
        }
    }

    /// The plan of `models` and nothing else, given the results `available`.
    fn plan(&self, models: Vec<ReadModel>, available: &BTreeSet<String>) -> Result<Plan, Stop> {
        let mut request = self.request.clone();
        request.selected = models.iter().map(|it| it.options.name.clone()).collect();
        let project = ReadProject {
            models,
            ..self.read.clone()
        };
        plan_project(&project, &request, available).map_err(|error| match error {
            PlanError::Refresh(errors) => Stop::Refused(refresh_diagnostics(self.project, &errors)),
            error => CliError::Internal(error.to_string()).into(),
        })
    }

    /// Computes what `steps` lacks and reads the `rows` of the one shown (MG-REQ-0680.3).
    fn rows(&mut self, steps: Steps<'p>, rows: (u64, u64)) -> Result<Page, Stop> {
        let store = stored::of_project(&self.context, self.read)??;
        if let Some(store) = &store {
            self.request.stored = store.stored().map_err(of_failure)?;
        }
        let (plan, mut pinned) = self.reusing(&steps)?;
        let scratch = self.cycle.scratch();
        if let Some(store) = &store {
            let (stored, wanted) = (&self.request.stored, needed_results(&plan));
            let read = store.stored_files(&plan, stored, &wanted, scratch);
            for (model, file) in read.map_err(of_failure)? {
                pinned.entry(model).or_insert(file);
            }
        }
        if let Some(reuse) = &self.reuse {
            let read = reuse.pinned(&self.context, &plan, scratch);
            for (model, file) in read.map_err(|found| *found)? {
                pinned.entry(model).or_insert(file);
            }
        }
        self.execute(steps, &plan, pinned, rows)
    }

    /// The plan of `steps`, which computes only what the step shown needs and no kept result
    /// gives, and the file of each candidate a run left that it reads. The rows of each result
    /// it reads are checked: one that does not match its checksum is computed (MG-REQ-0707.1).
    fn reusing(&self, steps: &Steps<'_>) -> Result<(Plan, BTreeMap<String, PathBuf>), Stop> {
        let mut damaged = BTreeSet::new();
        loop {
            let (plan, pinned) = self.reusing_but(steps, &damaged)?;
            let needed = needed_results(&plan);
            let known = damaged.len();
            for step in &plan.document().steps {
                let read = needed.contains(&step.model) || step.model == steps.target.0;
                if step.action == StepAction::Compute || !read {
                    continue;
                }
                let print = &step.fingerprint;
                let whole = if pinned.contains_key(&step.model) {
                    self.cycle.candidate_is_whole(print)?
                } else {
                    self.cycle
                        .verify(&BTreeSet::from([print.clone()]))?
                        .is_empty()
                };
                if !whole {
                    damaged.insert(print.clone());
                }
            }
            if damaged.len() == known {
                return Ok((plan, pinned));
            }
        }
    }

    /// [`Self::reusing`] with every result but the `damaged` ones, unchecked.
    fn reusing_but(
        &self,
        steps: &Steps<'_>,
        damaged: &BTreeSet<String>,
    ) -> Result<(Plan, BTreeMap<String, PathBuf>), Stop> {
        let kept = self.cycle.available().difference(damaged);
        let mut available: BTreeSet<String> = kept.cloned().collect();
        let mut pinned = BTreeMap::new();
        let plan = self.plan(steps.models.clone(), &available)?;
        for step in &plan.document().steps {
            if !available.contains(&step.fingerprint)
                && !damaged.contains(&step.fingerprint)
                && let Some(file) = self.cycle.candidate(&step.fingerprint)?
            {
                available.insert(step.fingerprint.clone());
                pinned.insert(step.model.clone(), file);
            }
        }
        let plan = self.plan(steps.models.clone(), &available)?;
        // Each step comes after the steps it reads.
        let mut needed = BTreeSet::from([steps.target.0.clone()]);
        for step in plan.document().steps.iter().rev() {
            if !needed.contains(&step.model) {
                available.insert(step.fingerprint.clone());
            } else if step.action == StepAction::Compute {
                needed.extend(step.inputs.iter().cloned());
            }
        }
        Ok((self.plan(steps.models.clone(), &available)?, pinned))
    }

    /// Executes `plan` with the works of `steps`, its skipped models read from `pinned` when
    /// the preview has not kept them, and reads the `rows` of the step shown.
    fn execute(
        &self,
        steps: Steps<'p>,
        plan: &Plan,
        pinned: BTreeMap<String, PathBuf>,
        rows: (u64, u64),
    ) -> Result<Page, Stop> {
        let (target, shown) = &steps.target;
        let planned = &plan.document().steps;
        let found = planned.iter().find(|step| step.model == *target);
        let found = found.ok_or_else(|| CliError::Internal(format!("no step `{shown}`")))?;
        let kept = planned
            .iter()
            .filter(|step| !(steps.text && step.model == *target))
            .map(|step| (step.model.clone(), step.fingerprint.clone()))
            .collect();
        let current = |name: &str| steps.names.contains(name) || self.project.model(name).is_some();
        self.cycle.keep_previews(&kept, &current)?;
        let result = match pinned.get(target) {
            Some(file) => file.clone(),
            None => self.cycle.result(&found.fingerprint),
        };
        let database = self.context.database;
        let computes = planned
            .iter()
            .any(|step| step.action == StepAction::Compute);
        let raw = steps.raw.filter(|_| computes);
        let mut work = Work {
            extractions: Vec::new(),
            bytes_scanned: None,
            raw_snapshot: raw.map(|raw| take_raw_snapshot(database, raw)),
            models: steps.works,
        };
        let adopted = Run::keeping(plan).with_pinned(pinned);
        match self.cycle.preview(&adopted, &mut work) {
            Ok(Executed::Finished { .. }) => {}
            Ok(Executed::Cancelled) => return Err(Stop::Cancelled),
            Err(error) => return Err(self.failed(error, &steps.names, shown)),
        }
        let page = read_page(database, self.context.ports.files, &result, rows).map_err(port)?;
        if steps.text {
            self.cycle.forget(&found.fingerprint)?;
        }
        Ok(page)
    }

    /// Why the preview stopped: a failure of a step of the model names the model and the step
    /// (MG-REQ-0680.2).
    fn failed(&self, error: RunError, names: &BTreeSet<String>, shown: &str) -> Stop {
        let RunError::Step(failure) = &error else {
            return error.into();
        };
        let is_python = self.model.options.path.ends_with(".py");
        let Some(code) = failure.code.filter(|_| names.contains(&failure.name)) else {
            return error.into();
        };
        if is_python {
            // The engine names the model and the step itself: the one that failed can be one
            // the step shown reads.
            return Diagnostic::of_code(code, failure.message.clone()).into();
        }
        let is_last = failure.name == self.model.options.name;
        let step = if is_last { shown } else { &failure.name };
        Diagnostic::of_code(code, self.named(step, &failure.message)).into()
    }
}

/// The models the steps of a preview read, with their works, and the raw tables and seeds.
struct Upstream<'w> {
    models: Vec<ReadModel>,
    found: Described<'w>,
    inputs: RunInputs<'w>,
}

/// What the steps added so far, and the models before them, give the next one.
struct Read<'w> {
    columns: BTreeMap<String, Vec<ResultColumn>>,
    schemas: BTreeMap<String, SchemaRef>,
    inputs: RunInputs<'w>,
    macros: Vec<String>,
}

/// Whether the values of `column` leave the engine exactly, so that its step can be kept.
fn carried(column: &ResultColumn) -> bool {
    schema(std::slice::from_ref(column)).is_ok_and(|schema| {
        let mut fields = schema.fields().iter();
        fields.all(|field| column_type(field.data_type()).is_ok())
    })
}

/// A port that failed while the project or a result was read, with the code of its kind when it
/// has one (MG-REQ-0153).
fn port(error: PortError) -> CliError {
    if error.code().is_some() {
        CliError::Port(error)
    } else {
        CliError::Unreadable(error.to_string())
    }
}

/// Why the raw store stopped the preview.
fn of_failure(failure: StepFailure) -> Stop {
    stored::of_failure(failure).map_or_else(Stop::Failed, Stop::from)
}
