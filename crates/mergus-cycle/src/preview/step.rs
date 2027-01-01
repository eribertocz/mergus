//! The preview of one step of a model on all the rows of its inputs (MG-REQ-0680).

// size: one command: what it reads, the steps of each language, and their execution

// The steps up to it are planned and executed as models of a run cycle of their own, whose
// results stay apart from the candidates. Nothing is loaded, gated, journaled or published:
// raw is read as the last loads left it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use arrow::datatypes::Schema;
use mergus_adapter::VersionRef;
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_contracts::{Diagnostic, Text, Told, text};
use mergus_load::{RunInputs, SqlCatalog, take_raw_snapshot};
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::{CancelToken, Database, PortError, Python, ResultColumn, types};
use mergus_project::{
    ModelLanguage, ProjectError, ReadModel, ReadProject, SqlSteps, WrittenStep, describe_query,
    read_sql_steps,
};

use self::past::Past;
use super::{Page, StepModels, as_text, crosses, read_page, salted};
use crate::compute::{
    Described, SqlModel, Tables, WorkContext, computed, is_raw, polars_work, python_model,
    run_inputs, steps_to, stored, work,
};
use crate::planning::{last_raw, request as plan_request, unplanned};
use crate::{
    CycleError, CyclePorts, Executed, ModelWork, ProjectView, Reuse, Run, RunError, Shaped, Stop,
    Work, find_model, named_model, needed_results, plan_project, project_diagnostic, reused,
    sharing, warning_diagnostic, with_share,
};

mod past;

/// The code of a step that DuckDB cannot prepare: that of the rule it breaks, `T202`.
const UNPREPARABLE: &str = "MG-0661";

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
    /// The version of the store whose tables it reads (MG-REQ-0680.5); `None` for those of now.
    pub at: Option<i64>,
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
    // Raw is the last complete one (MG-REQ-0757.2): nothing is loaded, and no intermediate is
    // stored.
    let mut request = plan_request(ports, BTreeSet::new())?;
    let past = asked.at.map(|at| VersionRef::new(at.to_string()));
    let raw = last_raw(ports, read, past.as_ref())?;
    request.versions = raw.tokens;
    // A version of before gives every table: nothing of another moment is read.
    let reuse = past.is_none().then(|| reused(ports, view));
    let reuse = reuse.transpose()?.flatten();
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
            work: work.clone(),
        },
        cycle: &cycle,
        read,
        reuse,
        model,
        request,
        past: asked.at.map(Past::new),
        at: raw.version,
    };
    let mut found = preview.shown(asked.step, (asked.offset, asked.limit))?;
    drop(preview);
    found.warnings.extend(ended(cycle)?);
    Ok(found)
}

/// Ends the cycle of a preview, which computed nothing to keep: its warnings.
fn ended(cycle: Run<'_>) -> Result<Vec<Diagnostic>, Stop> {
    let nothing = Ok(Executed::Finished {
        rows: BTreeMap::new(),
    });
    Ok(warnings(&cycle.finish(nothing).warnings)?)
}

/// The name of `step` of the model `model`: that of the model for its final query, which has none
/// (MG-REQ-0671.6).
fn shown_name<'s>(step: &'s WrittenStep, model: &'s str) -> &'s str {
    match step.name.as_str() {
        "" => model,
        name => name,
    }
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
    /// The version of the store that raw is read at; `None` before the first one.
    at: Option<VersionRef>,
    /// The tables of the version that `--at` names.
    past: Option<Past>,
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
    /// They, once it ran, when only its data say which ones it has.
    told: Arc<OnceLock<Vec<ResultColumn>>>,
    /// Whether its values are kept as text only, so that no later preview may read them.
    text: bool,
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
        let step = steps.target.1.clone();
        let (columns, told) = (steps.columns.clone(), Arc::clone(&steps.told));
        let mut page = self.rows(steps, rows)?;
        let columns = columns.or_else(|| told.get().cloned());
        for (shown, column) in page.columns.iter_mut().zip(columns.unwrap_or_default()) {
            shown.data_type = column.data_type;
        }
        let warnings = self.read.warnings.iter();
        Ok(PreviewedStep {
            step,
            page,
            warnings: warnings.map(warning_diagnostic).collect(),
        })
    }

    /// The steps of the `.py` model up to `step`: one child computes them together, so they are
    /// one model whose fingerprint is that of the whole file (MG-REQ-0680.3).
    fn python(&mut self, step: Option<&str>) -> Result<Steps<'p>, Stop> {
        let python = self.context.python;
        let python = python.ok_or_else(|| CycleError::Internal(text!("cycle-no-python")))?;
        // The project was read: what its models have wrong was said then.
        let read = python_model(
            &self.context,
            self.read,
            python,
            (self.model, &self.model.tables()),
        )
        .map_err(|error| CycleError::Unreadable(error.text()))?;
        let step = step.unwrap_or(&read.name).to_owned();
        let step = step.as_str();
        let names: BTreeSet<String> = read.steps.iter().map(|step| step.name.clone()).collect();
        if !names.contains(step) {
            let names = names.iter().map(String::as_str);
            return Err(CycleError::unknown("step", step, names).into());
        }
        let mut model = self.model.clone();
        model.options.name = step.to_owned();
        model.options.options.clear();
        model.tests.clear();
        steps_to(&read, Some(step))?;
        let model = salted(model, &[format!("step {step}")]);
        let Upstream {
            mut models,
            found,
            inputs,
        } = self.upstream(std::slice::from_ref(&model))?;
        let shown = (self.model, Some(step));
        let from = (&found.tables, &inputs);
        let mut raw = found.raw;
        let work = polars_work(&self.context, self.read, shown, from, &mut raw)?;
        let mut works = found.models;
        works.insert(step.to_owned(), Box::new(work));
        models.push(model);
        Ok(Steps {
            models,
            works,
            raw,
            target: (step.to_owned(), step.to_owned()),
            columns: None,
            told: Arc::default(),
            text: false,
            names,
        })
    }

    /// The steps of the `.sql` model up to `step`, each a segment of its own; a step whose
    /// result cannot leave the engine is computed again in each one that reads it.
    fn sql(&mut self, step: Option<&str>) -> Result<Steps<'p>, Stop> {
        let written = self.written();
        // The final query has no name of its own: it is the model.
        let whole = self.model.options.name.as_str();
        let names = || written.steps.iter().map(|step| shown_name(step, whole));
        let target = match step {
            Some(step) => names()
                .position(|name| name == step)
                .ok_or_else(|| CycleError::unknown("step", step, names()))?,
            None => written.steps.len().saturating_sub(1),
        };
        let parser = self.context.ports.sql_parser;
        let mut split = StepModels::new(self.model, &written, parser).map_err(port)?;
        let mut drafts = Vec::new();
        for position in split.up_to(target) {
            drafts.extend(split.at(position, parser).map_err(port)?);
        }
        let upstream = self.upstream(&drafts)?;
        let mut names: BTreeSet<String> = names().map(str::to_owned).collect();
        names.insert(whole.to_owned());
        let mut steps = Steps {
            models: upstream.models,
            works: upstream.found.models,
            raw: upstream.found.raw,
            target: (String::new(), String::new()),
            columns: None,
            told: Arc::default(),
            text: false,
            names,
        };
        let mut from = Read {
            tables: upstream.found.tables,
            inputs: upstream.inputs,
        };
        for position in split.up_to(target) {
            let is_last = position + 1 == written.steps.len();
            let place = (position, position == target, is_last);
            let shown = written.steps.get(position);
            let shown = shown.map_or(whole, |step| shown_name(step, whole));
            self.add(&mut split, (place, shown), &mut from, &mut steps)?;
        }
        Ok(steps)
    }

    /// Adds to `steps` the step `shown` of `split`, at its position, given whether it is the
    /// one shown and whether it is the last of the model; or holds it in `split` when its
    /// result cannot leave the engine and it is only read. The last one gives the declared columns.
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
        steps.columns = None;
        let is_shaped = split.is_shaped_by_data(position);
        let mut sql = if is_last {
            last(&model, is_shaped)?
        } else {
            let types = match is_shaped {
                true => None,
                false => Some(self.described((&model, shown), from)?),
            };
            // Only its data say its columns, or its values stay in the engine: the steps after it
            // compute it again.
            let is_held = !types.as_ref().is_some_and(|it| it.iter().all(crosses));
            if is_held && !is_target {
                split.hold(position);
                return Ok(());
            }
            self.middle((&mut model, shown), types, from, steps)?
        };
        sql.personal = self.read.is_personal(self.model);
        let raw = &mut steps.raw;
        let reads = (&sql, &from.tables);
        let segment = computed(&self.context, self.read, reads, &from.inputs, raw)?;
        let name = model.options.name.clone();
        steps.works.insert(name.clone(), Box::new(segment));
        steps.models.push(model);
        from.tables.models.insert(name.clone(), sql.output);
        if is_target {
            steps.target = (name, shown.to_owned());
        }
        Ok(())
    }

    /// The query of the step `shown`, `model`, which is not the last one and whose columns are
    /// `types`; `None` when only its data say them. What it has of a type that a run cannot carry
    /// is given as text.
    fn middle(
        &self,
        (model, shown): (&mut ReadModel, &str),
        types: Option<Vec<ResultColumn>>,
        from: &Read<'p>,
        steps: &mut Steps<'p>,
    ) -> Result<SqlModel, Stop> {
        let Some(types) = types else {
            let mut sql = given(model, &[]);
            sql.shaped = Some(Shaped::Any(Arc::clone(&steps.told)));
            return Ok(sql);
        };
        let mut sql = given(model, &types);
        if !types.iter().all(crosses) {
            let parser = self.context.ports.sql_parser;
            *model = as_text(model, &types, &crosses, parser).map_err(port)?;
            sql = given(model, &self.described((model, shown), from)?);
            steps.text = true;
        }
        steps.columns = Some(types);
        Ok(sql)
    }

    /// The columns of the step `shown`, as `model`, prepared against those of what it reads.
    fn described(
        &self,
        (model, shown): (&ReadModel, &str),
        from: &Read<'_>,
    ) -> Result<Vec<ResultColumn>, Stop> {
        let mut tables = Vec::new();
        for (name, table) in SqlModel::names(model) {
            tables.push((name, from.tables.columns(self.read, &table)?));
        }
        let tables = tables.iter();
        let tables = tables.map(|(name, columns)| (name.as_str(), columns.as_slice()));
        describe_query(self.context.database, &model.code, tables).map_err(|error| match error {
            PortError::Refused { said, .. } => {
                let message = text!("project-pauta-refused", error = said);
                Diagnostic {
                    rule: Some("T202".to_owned()),
                    ..Diagnostic::of_code(UNPREPARABLE, self.named(shown, message))
                }
                .into()
            }
            error => port(error).into(),
        })
    }

    /// The steps of the `.sql` model: the whole query is one when it cannot be divided.
    fn written(&self) -> SqlSteps {
        let code = &self.model.code;
        read_sql_steps(code).unwrap_or_else(|| SqlSteps {
            recursive: false,
            steps: vec![WrittenStep {
                name: self.model.options.name.clone(),
                language: ModelLanguage::Sql,
                title: None,
                text: code.clone(),
                header: Default::default(),
            }],
        })
    }

    /// `message`, of the step `step` of the model (MG-REQ-0680.2).
    fn named(&self, step: &str, message: Text) -> Text {
        let model = &self.model.options.name;
        text!("cycle-model-step", model, step, message)
    }

    /// The models `drafts` read, directly or through others, each with its work, and the raw
    /// tables and seeds all of them read.
    fn upstream(&mut self, drafts: &[ReadModel]) -> Result<Upstream<'p>, Stop> {
        if self.past.is_some() {
            return self.upstream_then(drafts);
        }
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
        let inputs = run_inputs(&self.context, self.read, &plan, self.at.as_ref())?;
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
        let steps = plan.document().steps.iter();
        let read: BTreeSet<&String> = steps.flat_map(|step| &step.inputs).collect();
        let unread = read
            .into_iter()
            .filter(|input| is_raw(input) && !inputs.columns().contains_key(&input.to_lowercase()));
        let declared = unread.filter_map(|input| self.read.declaration(input));
        let missing: Vec<Diagnostic> = declared
            .map(|declaration| match &self.past {
                Some(past) => past.missing(&declaration.name),
                None => project_diagnostic(&ProjectError::Pauta(declaration.missing())),
            })
            .collect();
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
        let models = match &self.past {
            Some(past) => past.among(self.read, models),
            None => models,
        };
        let project = ReadProject {
            models,
            ..self.read.clone()
        };
        // What a step reads can be outside `models`: the whole project locates it.
        plan_project(&project, &request, available).map_err(|error| unplanned(self.read, error))
    }

    /// Computes what `steps` lacks and reads the `rows` of the one shown (MG-REQ-0680.3).
    fn rows(&mut self, steps: Steps<'p>, rows: (u64, u64)) -> Result<Page, Stop> {
        if let Some(past) = &self.past {
            let files = past.files.clone();
            let (plan, mut pinned) = self.reusing(&steps)?;
            pinned.extend(files);
            return self.execute(steps, &plan, pinned, rows);
        }
        let store = stored::of_project(&self.context.ports, self.context.database, self.read)?;
        self.request.stored = store.stored()?.fingerprints();
        let (plan, mut pinned) = self.reusing(&steps)?;
        let scratch = self.cycle.scratch();
        let (stored, wanted) = (&self.request.stored, needed_results(&plan));
        let read = store.stored_files(&plan, stored, &wanted, scratch);
        for (model, file) in read? {
            pinned.entry(model).or_insert(file);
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
        let is_text = |given: &Vec<ResultColumn>| !given.iter().all(crosses);
        if steps.text || steps.told.get().is_some_and(is_text) {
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
        Diagnostic {
            rule: failure.rule.clone(),
            ..Diagnostic::of_code(code, self.named(step, failure.message.clone()))
        }
        .into()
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
    tables: Tables,
    inputs: RunInputs<'w>,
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

/// The query of the last step of a model, `model`, which gives the declared columns; when
/// `is_shaped`, only its data say which ones it has.
fn last(model: &ReadModel, is_shaped: bool) -> Result<SqlModel, Stop> {
    let mut sql = SqlModel::of(model)?;
    sql.shaped = is_shaped.then(|| {
        let mut declaration = model.declaration.clone();
        declaration.with_code(&model.code);
        Shaped::Declared(Box::new(declaration))
    });
    Ok(sql)
}

/// The query of the step `model`, which gives the columns `types`.
fn given(model: &ReadModel, types: &[ResultColumn]) -> SqlModel {
    let fields = types
        .iter()
        .filter_map(|column| types::field(&column.name, &column.data_type));
    let output: Vec<_> = fields.collect();
    SqlModel::giving(model, Arc::new(Schema::new(output)))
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
            rule: None,
            name: "orders".to_owned(),
            code: Some("MG-0708"),
            message: Text::verbatim("it stays"),
        });
        let found = warnings(&[left]).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].warning && found[0].code == "MG-0708", "{found:?}");
    }
}
