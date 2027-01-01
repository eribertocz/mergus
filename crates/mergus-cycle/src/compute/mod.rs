//! The read project mapped onto the [`Work`] of a run: one [`SqlWork`] per `.sql` model the
//! plan can compute, through `mergus-engine-duckdb`, whose text reads each input by its local
//! name (MG-REQ-0388) and gives the declared columns (MG-REQ-0604), and one Polars work per
//! `.py` model ([`polars`]). A model that reads `raw.<table>` gets the store, attached
//! read-only at the one version of raw that the run reads (MG-REQ-0754.4,
//! MG-REQ-0515). The bytes the computed steps scan are measured at that
//! snapshot (MG-REQ-0718.2).

mod columns;
mod examples;
mod in_place;
mod inputs;
mod polars;
mod source;
pub(crate) mod stored;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use arrow::datatypes::SchemaRef;

use mergus_contracts::generated::mergus_plan_v1::Step as PlanStep;
use mergus_contracts::text;
use mergus_load::{
    RAW, RawOffTable, RunInputs, SqlCatalog, measure_raw, store_of, take_raw_snapshot,
};
use mergus_plan::Plan;
use mergus_ports::{Database, Python, SqlText};
use mergus_project::{ReadModel, ReadProject, declared_result, model_sql};

pub(crate) use columns::{Tables, declared};
pub use examples::{TriedModel, try_examples};
pub use inputs::attached_source;
pub(crate) use inputs::{Tokens, open_loads, raw_read, run_inputs, states};
pub(crate) use polars::{polars_work, python_model, steps_to};
pub use source::attach_source;

use crate::{
    CycleError, CyclePorts, InPlace, ModelWork, Shaped, SqlInput, SqlRead, SqlWork, Stop, Work,
    find_model,
};
use examples::tried_first;
use in_place::{in_place, read_in_place};

/// What the work of a run needs besides the project.
pub struct WorkContext<'a> {
    /// The ports.
    pub ports: CyclePorts<'a>,
    /// The DuckDB of the works, which spills into the scratch directory.
    pub database: &'a dyn Database,
    /// The Python of the Polars steps, located once per run; `None` without a `.py` model.
    pub python: Option<&'a dyn Python>,
    /// The run's scratch directory, where the Polars steps are planned.
    pub scratch: PathBuf,
    /// The work folder of the project, where the loads keep what they read until it is in the
    /// store (MG-REQ-0469.1).
    pub work: PathBuf,
}

/// The works of the models of a run, described once, before anything is computed.
pub(crate) struct Described<'w> {
    /// The work of each model the run can compute.
    pub(crate) models: BTreeMap<String, Box<dyn ModelWork + 'w>>,
    /// The store the models read raw from, when one does.
    pub(crate) raw: Option<SqlCatalog>,
    /// The tables that they read and give.
    pub(crate) tables: Tables,
}

/// The work of every step of `plan` that is not reused from another environment, whose raw
/// tables and seeds `inputs` describes. `schemas` are those of the results of the models the
/// plan reads and leaves out (MG-REQ-0717.1). A step `plan` skips has its work too: the plan made
/// again without a damaged result can compute it (MG-REQ-0707.1). Every model is described before anything
/// executes, and every external table that one reads is checked against its declaration.
///
/// # Errors
///
/// Stops with the diagnostics of the external tables, and of a Python model that does not give its
/// declared columns. Fails with [`CycleError::Internal`] for a plan that does not fit `project`,
/// and when a port fails.
pub(crate) fn work<'w, 'a: 'w>(
    context: &WorkContext<'a>,
    project: &ReadProject,
    plan: &Plan,
    inputs: &RunInputs<'w>,
    schemas: BTreeMap<String, SchemaRef>,
) -> Result<Described<'w>, Stop> {
    let mut tables = Tables {
        raw: inputs.columns().clone(),
        models: schemas,
    };
    let steps = &plan.document().steps;
    let of_step = |step: &PlanStep| Ok(model_of(project, step)?.declaration.referenced());
    let checked: Vec<BTreeSet<String>> = steps
        .iter()
        .map(of_step)
        .collect::<Result<_, CycleError>>()?;
    let read = steps.iter().flat_map(|step| &step.inputs);
    let read: BTreeSet<&String> = read.chain(checked.iter().flatten()).collect();
    tables.checked(project, read.into_iter())?;
    let mut models: BTreeMap<String, Box<dyn ModelWork + 'w>> = BTreeMap::new();
    let mut raw = None;
    for step in steps {
        let model = model_of(project, step)?;
        let works = !plan.reused(&step.model);
        if model.options.path.ends_with(".py") {
            let from = (&tables, inputs);
            let work = polars_work(context, project, (model, None), from, &mut raw)?;
            if works {
                let work = tried_first(context, project, model, Box::new(work))?;
                models.insert(step.model.clone(), work);
            }
        } else if works {
            let sql = SqlModel {
                personal: project.is_personal(model),
                ..SqlModel::of(model)?
            };
            let work = computed(context, project, (&sql, &tables), inputs, &mut raw)?;
            let work = tried_first(context, project, model, Box::new(work))?;
            models.insert(step.model.clone(), work);
        }
        let given = declared(&model.declaration)?;
        tables.models.insert(step.model.clone(), given);
    }
    Ok(Described {
        models,
        raw,
        tables,
    })
}

impl<'w> Described<'w> {
    /// The work of `plan`, which reads `inputs`: the models, and, when a step it
    /// computes reads raw, the bytes these steps scan and the snapshot of raw they read.
    pub(crate) fn of_plan<'a: 'w>(
        self,
        context: &WorkContext<'a>,
        plan: &Plan,
        inputs: &RunInputs<'w>,
    ) -> Work<'w> {
        let scanned = inputs.scanned(plan);
        let raw = self.raw.filter(|_| !scanned.is_empty());
        Work {
            bytes_scanned: raw
                .clone()
                .map(|raw| measure_raw(context.database, raw, scanned)),
            raw_snapshot: raw.map(|raw| take_raw_snapshot(context.database, raw)),
            models: self.models,
        }
    }
}

/// A query of a model, and what it reads and gives.
pub(crate) struct SqlModel {
    /// The query that runs: the text of the person in one that gives the declared columns.
    pub(crate) sql: SqlText,
    /// The columns that the text of the person has to give, when only its data say which ones it
    /// gives.
    pub(crate) shaped: Option<Shaped>,
    /// Each name that the text reads a table by, with the table.
    pub(crate) reads: Vec<(String, String)>,
    /// The file of the text of the person; `None` when the text is of Mergus.
    pub(crate) path: Option<String>,
    /// Whether it reads or gives a column of personal data.
    pub(crate) personal: bool,
    /// Its columns.
    pub(crate) output: SchemaRef,
}

impl SqlModel {
    /// The query of `model`, which gives its declared columns.
    ///
    /// # Errors
    ///
    /// Fails as [`declared`] does.
    pub(crate) fn of(model: &ReadModel) -> Result<Self, CycleError> {
        let declaration = &model.declaration;
        let shaped = model.query.as_ref().is_some_and(|it| it.shaped_by_data);
        Ok(Self {
            sql: declared_result(declaration, &model.code),
            shaped: shaped.then(|| Shaped::Declared(Box::new(declaration.clone()))),
            reads: Self::names(model),
            path: Some(model.options.path.clone()),
            personal: false,
            output: declared(declaration)?,
        })
    }

    /// The query of the step `model` of a preview, which gives the columns `output`.
    pub(crate) fn giving(model: &ReadModel, output: SchemaRef) -> Self {
        Self {
            sql: model_sql(&model.code),
            shaped: None,
            reads: Self::names(model),
            path: Some(model.options.path.clone()),
            personal: false,
            output,
        }
    }

    /// Each name that the SQL of `model` reads a table by, with the table: a local name may be
    /// written in more than one way.
    pub(crate) fn names(model: &ReadModel) -> Vec<(String, String)> {
        let Some(query) = &model.query else {
            return Vec::new();
        };
        let tables = model.tables();
        let names = query.names.iter();
        let names = names.filter_map(|(local, names)| Some((names, tables.get(local)?)));
        names
            .flat_map(|(names, table)| names.iter().map(|name| (name.clone(), table.clone())))
            .collect()
    }
}

/// The DuckDB work of the query `sql`, which reads `tables` and those of `inputs`: the store it
/// reads raw from, resolved once into `raw`, and the sources it reads in place.
pub(crate) fn computed<'a>(
    context: &WorkContext<'a>,
    project: &ReadProject,
    (sql, tables): (&SqlModel, &Tables),
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<SqlWork<'a>, Stop> {
    let read: BTreeSet<String> = sql.reads.iter().map(|(_, table)| table.clone()).collect();
    let read: Vec<String> = read.into_iter().collect();
    let (in_place, catalogs) = attached(context, project, &read, inputs, raw)?;
    let mut results = Vec::new();
    // A raw table is read from the store, not from a boundary.
    for name in read.iter().filter(|table| !is_raw(table)) {
        results.push(SqlInput {
            schema: tables.result(name)?,
            name: name.clone(),
            boundary: None,
        });
    }
    let reads = sql.reads.iter().map(|(name, table)| {
        Ok(SqlRead {
            name: name.clone(),
            columns: tables.seen(project, table)?,
            named: tables.named(project, table),
            table: table.clone(),
        })
    });
    Ok(SqlWork {
        database: context.database,
        files: context.ports.files,
        sql: sql.sql.clone(),
        shaped: sql.shaped.clone(),
        path: sql.path.clone(),
        personal: sql.personal,
        reads: reads.collect::<Result<_, CycleError>>()?,
        catalogs,
        in_place,
        inputs: results,
        output: sql.output.clone(),
    })
}

/// What a segment that reads the tables `read` attaches: the sources of those `inputs` reads in
/// place, and the store when it reads another table of raw, resolved once into `raw`. Or
/// the diagnostic of a source or a store that cannot be used.
pub(crate) fn attached(
    context: &WorkContext<'_>,
    project: &ReadProject,
    read: &[String],
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<(InPlace, Vec<SqlCatalog>), Stop> {
    let off = read_in_place(read, inputs.raw_off());
    let stores = raw_stores(context, project, read, (inputs, &off), raw)?;
    let in_place = in_place(&context.ports, project, read, &off, !stores.is_empty())?;
    Ok((in_place, stores))
}

/// The model of `step`.
fn model_of<'p>(project: &'p ReadProject, step: &PlanStep) -> Result<&'p ReadModel, CycleError> {
    find_model(project, &step.model)
        .ok_or_else(|| CycleError::Internal(text!("cycle-no-model", name = &step.model)))
}

/// Whether the reference `input` names a table of raw.
pub(crate) fn is_raw(input: &str) -> bool {
    input
        .split_once('.')
        .is_some_and(|(schema, _)| schema.eq_ignore_ascii_case(RAW))
}

/// The stores a segment that reads `inputs` reads: the project's when it reads `raw.<table>` other
/// than the tables `off` of sources it reads in place, resolved once into `raw` for the whole
/// run, else none. Returns the diagnostic of a store that cannot be used.
fn raw_stores(
    context: &WorkContext<'_>,
    project: &ReadProject,
    inputs: &[String],
    (held, off): (&RunInputs<'_>, &[&RawOffTable]),
    raw: &mut Option<SqlCatalog>,
) -> Result<Vec<SqlCatalog>, Stop> {
    let in_raw = |input: &String| {
        let lower = input.to_lowercase();
        is_raw(input) && !off.iter().any(|table| table.table == lower)
    };
    if !inputs.iter().any(in_raw) {
        return Ok(Vec::new());
    }
    if let Some(found) = raw {
        return Ok(vec![found.clone()]);
    }
    let found = match held.store() {
        Some(store) => store.clone(),
        None => raw_input(context, project)?,
    };
    *raw = Some(found.clone());
    Ok(vec![found])
}

/// The store of `project`, as its environment sees it.
fn raw_input(context: &WorkContext<'_>, project: &ReadProject) -> Result<SqlCatalog, Stop> {
    let ports = &context.ports;
    let secrets = ports.catalog_secrets();
    let store = store_of(&project.configuration, &project.root, &secrets, ports.files);
    Ok(store?)
}
