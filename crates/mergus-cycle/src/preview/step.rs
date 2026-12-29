//! The preview of one step of a model on all the rows of its inputs (MG-REQ-0680).

// size: one command: what it reads, the steps of each language, and their execution

// The steps up to it are planned and executed as models of a run cycle of their own, whose
// results stay apart from the candidates. Nothing is loaded, gated, journaled or published:
// raw is read as the last loads left it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use arrow::datatypes::SchemaRef;
use mergus_contracts::generated::mergus_events_v1::UsedParameter;
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_contracts::{Diagnostic, Text, Told, text};
use mergus_load::{RunInputs, SqlCatalog, take_raw_snapshot};
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::types::{self, Carried};
use mergus_ports::{CancelToken, Database, PortError, Python, ResultColumn};
use mergus_project::{
    KnownTables, LayoutError, Model, ModelLanguage, Publication, ReadModel, ReadProject,
    WrittenStep, read_sql_steps,
};

use super::parameters::{parameter_value, used_parameters};
use super::{Page, StepModels, as_text, read_page, salted};
use crate::compute::{
    Described, SqlModel, WorkContext, carried, computed, described, is_raw, loaded_inputs,
    polars_work, python_model, step_parameters, steps_to, stored, stored_columns, work,
};
use crate::planning::{last_tokens, request as plan_request, unplanned};
use crate::{
    CycleError, CyclePorts, Executed, ModelWork, ProjectView, Reuse, Run, RunError, Stop, Work,
    find_model, named_model, needed_results, plan_project, project_diagnostic, reused,
    run_parameters, sharing, warning_diagnostic, with_share,
};

/// The code of a `.sql` step the engine cannot prepare (MG-REQ-0604), such as one that reads a
/// raw table that does not exist yet.
const UNPREPARABLE: &str = "MG-0601";

/// The step a preview shows, and which of its rows.
#[derive(Clone, Copy, Debug)]
pub struct StepRequest<'a> {
    /// The model.
    pub model: &'a str,
    /// Its step; `None` for the last one.
    pub step: Option<&'a str>,
    /// How many rows to skip.
    pub offset: u64,
    /// The most rows to give.
    pub limit: u64,
}

impl StepRequest<'_> {
    /// Its model in `read`, and the DuckDB that computes it.
    ///
    /// # Errors
    ///
    /// Fails when the project has no such model, or no DuckDB is available: a command can say it
    /// before it prepares a Python.
    pub fn found<'p>(
        &self,
        ports: &CyclePorts<'p>,
        read: &'p ReadProject,
    ) -> Result<(&'p ReadModel, &'p dyn Database), CycleError> {
        let model = named_model(read, self.model)?;
        Ok((model, ports.needed_database()?))
    }
}

/// A step computed, and the rows asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewedStep {
    /// The step.
    pub step: String,
    /// Its rows.
    pub page: Page,
    /// The parameters it was computed with (MG-REQ-0697.3).
    pub parameters: Vec<UsedParameter>,
    /// What does not fail the preview: the Python functions the project applies to rows
    /// (MG-REQ-0689), and what its cycle could not clean.
    pub warnings: Vec<Diagnostic>,
}

/// Computes the step `asked` of `view` in a run cycle of its own, the run `run.0`, until `run.1`
/// is set, with `python` for its Polars steps.
///
/// # Errors
///
/// Stops when the project has no such model or step, no DuckDB is available, a step cannot be
/// computed, or the preview is cancelled.
pub fn preview_step(
    ports: &CyclePorts<'_>,
    view: &ProjectView,
    python: Option<&dyn Python>,
    run: (&str, &CancelToken),
    asked: &StepRequest<'_>,
) -> Result<PreviewedStep, Stop> {
    let read = &view.read;
    let (model, database) = asked.found(ports, read)?;
    // The raw tokens are those of the last loads (MG-REQ-0711.1): nothing is extracted, and no
    // intermediate is stored.
    let mut request = plan_request(ports, BTreeSet::new())?;
    request.stores = false;
    request.versions = last_tokens(ports, read)?;
    let reuse = reused(ports, view)?;
    if let Some(reuse) = &reuse {
        reuse.give(&mut request);
    }
    let work = ports.work(&read.root, &read.configuration)?;
    let cycle = Run::begin_preview(ports.files, &work, run.0, run.1.clone(), asked.model)?;
    // MG-REQ-1053.2: DuckDB spills into the private scratch directory, removed with it.
    let spilling = database.spilling_to(cycle.scratch());
    let database = spilling.as_deref().unwrap_or(database);
    let shared = sharing(database).map_err(CycleError::Port)?;
    let (database, cycle) = with_share(shared.as_ref(), database, cycle);
    let mut preview = Preview {
        context: WorkContext {
            ports: ports.clone(),
            database,
            python,
            scratch: cycle.scratch().to_path_buf(),
            parameters: run_parameters(&request),
        },
        cycle: &cycle,
        read,
        reuse,
        model,
        request,
    };
    let mut found = preview.shown(asked.step, (asked.offset, asked.limit))?;
    drop(preview);
    let nothing = Ok(Executed::Finished {
        rows: BTreeMap::new(),
    });
    let left = &cycle.finish(nothing).warnings;
    found.warnings.extend(warnings(left)?);
    Ok(found)
}

/// What a cycle could not clean, as warnings.
fn warnings(errors: &[RunError]) -> Result<Vec<Diagnostic>, CycleError> {
    let warning = |error: &RunError| {
        Ok(Diagnostic {
            warning: true,
            ..error.diagnostic()?
        })
    };
    errors.iter().map(warning).collect()
}

/// The preview of `model`.
struct Preview<'p> {
    context: WorkContext<'p>,
    cycle: &'p Run<'p>,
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
    fn shown(&mut self, step: Option<&str>, rows: (u64, u64)) -> Result<PreviewedStep, Stop> {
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
        let warnings = self.read.warnings.iter();
        Ok(PreviewedStep {
            step,
            page,
            parameters,
            warnings: warnings.map(warning_diagnostic).collect(),
        })
    }

    /// The steps of the `.py` model up to `step`: one child computes them together, so they are
    /// one model whose fingerprint is that of the whole file (MG-REQ-0680.3).
    fn python(&self, step: Option<&str>) -> Result<Steps<'p>, Stop> {
        let name = &self.model.options.name;
        let step = step.unwrap_or(name);
        let python = self.context.python;
        let python = python.ok_or_else(|| CycleError::Internal(text!("cycle-no-python")))?;
        // The project was read: what its models have wrong was said then.
        let read = python_model(&self.context, self.read, python, self.model)
            .map_err(|error| CycleError::Unreadable(error.text()))?;
        let names: BTreeSet<String> = read.steps.iter().map(|step| step.name.clone()).collect();
        if !names.contains(step) {
            let names = names.iter().map(String::as_str);
            return Err(CycleError::unknown("step", step, names).into());
        }
        let mut model = self.model.clone();
        model.options.name = step.to_owned();
        model.options.publication = Publication::Intermediate;
        model.options.options.clear();
        model.tests.clear();
        let read = steps_to(&self.context, self.read, &read, Some(step))?;
        let parameters = step_parameters(&read);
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
        let (work, _) = polars_work(&self.context, self.read, shown, results, &inputs, &mut raw)?;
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
        let written = self.written()?;
        let names = || written.iter().map(|step| step.name.as_str());
        let target = match step {
            Some(step) => names()
                .position(|name| name == step)
                .ok_or_else(|| CycleError::unknown("step", step, names()))?,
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
        if is_last {
            sql.columns = carried(&model, sql.columns)?;
        }
        let types = sql.columns.clone();
        if !types.iter().all(crosses) {
            split.hold(position);
            if !is_target {
                return Ok(());
            }
            model = as_text(&model, &types, &crosses, parser).map_err(port)?;
            sql = self.described((&model, shown), from, steps)?;
            steps.text = true;
        }
        // The parameters and the macros of the project enter its fingerprint like those of a
        // model (MG-REQ-0696, MG-REQ-0644).
        model.parameters.clone_from(&sql.parameters);
        let model = salted(model, &self.salt(&sql.parameters));
        let given = (&sql, (&from.columns, &from.schemas), from.macros.clone());
        let raw = &mut steps.raw;
        let segment = computed(&self.context, self.read, &model, &from.inputs, given, raw)?;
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
        let found = described(&self.context, &known, self.read, model, columns, schemas);
        let mut sql = found.map_err(|stop| match stop {
            Stop::Refused(mut found) => {
                for diagnostic in &mut found {
                    diagnostic.message = self.named(shown, diagnostic.message.clone());
                }
                Stop::Refused(found)
            }
            stop => stop,
        })?;
        let name = &model.options.name;
        sql.columns = stored_columns(name, shown, sql.columns, &mut Vec::new());
        Ok(sql)
    }

    /// The steps of the `.sql` model.
    fn written(&self) -> Result<Vec<WrittenStep>, Stop> {
        // Reading the project already refused a model that has none, or that starts with
        // `WITH RECURSIVE`.
        read_sql_steps(&self.model.options.path, &self.model.code).map_err(|error| match error {
            LayoutError::Invalid(errors) => {
                Stop::Refused(errors.iter().map(project_diagnostic).collect())
            }
            error => CycleError::Unreadable(error.text()).into(),
        })
    }

    /// `message`, of the step `step` of the model (MG-REQ-0680.2).
    fn named(&self, step: &str, message: Text) -> Text {
        let model = &self.model.options.name;
        text!("cycle-model-step", model, step, message)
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
            if let Some(model) = find_model(self.read, name)
                && names.insert(name)
            {
                pending.extend(&model.inputs);
                models.push(model.clone());
            }
        }
        let every = models.iter().chain(drafts).cloned().collect();
        let plan = self.plan(every, &BTreeSet::new())?;
        let inputs = loaded_inputs(&self.context, self.read, &plan)?;
        self.loaded(&plan, &inputs)?;
        let plan = self.plan(models.clone(), &BTreeSet::new())?;
        let found = work(&self.context, self.read, &plan, &inputs, BTreeMap::new())?;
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
                let reads = if find_model(self.read, &step.model).is_some() {
                    text!("cycle-model", name = &step.model)
                } else {
                    text!(
                        "cycle-step-of",
                        model = &self.model.options.name,
                        step = &step.model
                    )
                };
                missing.push(Diagnostic::of_code(
                    UNPREPARABLE,
                    text!(
                        "cycle-never-loaded",
                        reads,
                        input,
                        model = &self.model.options.name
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
        // What a step reads can be outside `models`: the whole project locates it.
        plan_project(&project, &request, available).map_err(|error| unplanned(self.read, error))
    }

    /// Computes what `steps` lacks and reads the `rows` of the one shown (MG-REQ-0680.3).
    fn rows(&mut self, steps: Steps<'p>, rows: (u64, u64)) -> Result<Page, Stop> {
        let store = stored::of_project(&self.context.ports, self.context.database, self.read)?;
        if let Some(store) = &store {
            self.request.stored = store.stored()?;
        }
        let (plan, mut pinned) = self.reusing(&steps)?;
        let scratch = self.cycle.scratch();
        if let Some(store) = &store {
            let (stored, wanted) = (&self.request.stored, needed_results(&plan));
            let read = store.stored_files(&plan, stored, &wanted, scratch);
            for (model, file) in read? {
                pinned.entry(model).or_insert(file);
            }
        }
        if let Some(reuse) = &self.reuse {
            let read = reuse.pinned(&self.context, (&plan, &BTreeSet::new()), scratch);
            for (model, file) in read? {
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
        let found =
            found.ok_or_else(|| CycleError::Internal(text!("cycle-no-step", name = shown)))?;
        let kept = planned
            .iter()
            .filter(|step| !(steps.text && step.model == *target))
            .map(|step| (step.model.clone(), step.fingerprint.clone()))
            .collect();
        let current =
            |name: &str| steps.names.contains(name) || find_model(self.read, name).is_some();
        self.cycle.keep_previews(&kept, &current)?;
        let result = match pinned.get(target) {
            Some(file) => file.clone(),
            None => self.cycle.result(&found.fingerprint),
        };
        let database = self.context.database;
        let mut work = Work {
            extractions: Vec::new(),
            bytes_scanned: None,
            raw_snapshot: (steps.raw).map(|raw| take_raw_snapshot(database, raw)),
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
        Diagnostic::of_code(code, self.named(step, failure.message.clone())).into()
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
fn crosses(column: &ResultColumn) -> bool {
    matches!(types::carried(&column.data_type), Carried::Same(_))
}

/// A port that failed while the project or a result was read, with the code of its kind when it
/// has one (MG-REQ-0153).
fn port(error: PortError) -> CycleError {
    if error.code().is_some() {
        CycleError::Port(error)
    } else {
        CycleError::Unreadable(error.text())
    }
}

#[cfg(test)]
mod tests {
    use super::{RunError, warnings};
    use mergus_contracts::Text;
    use mergus_plan::StepFailure;

    /// What a preview could not clean does not fail it (MG-REQ-0680).
    #[test]
    fn mg_req_0680_what_is_left_uncleaned_is_a_warning() {
        let left = RunError::Step(StepFailure {
            name: "orders".to_owned(),
            code: Some("MG-0708"),
            message: Text::verbatim("it stays"),
        });
        let found = warnings(&[left]).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].warning && found[0].code == "MG-0708", "{found:?}");
    }
}
