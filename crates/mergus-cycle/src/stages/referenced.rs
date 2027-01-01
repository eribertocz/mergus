//! The values of raw that the `reference` checks of a run look for (MG-REQ-0803.4): copied once,
//! from the version of raw that its models read, for the sessions of the tests, which attach
//! nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::datatypes::Schema;
use mergus_load::RunInputs;
use mergus_ports::{SqlText, quote_identifier, sql};
use mergus_project::{Declaration, ReadProject};

use super::Stage;
use crate::compute::{SqlModel, Tables, computed, declared, is_raw};
use crate::planning::Files;
use crate::{CycleError, ModelWork, RunError, StepContext, Stop};

/// The folder of these values, in the scratch directory of a run.
const REFERENCED: &str = "referenced";

/// The name that the query of a table reads it by.
const TABLE: &str = "referenced";

/// The file of each table of raw among `named`, those that the checks of the run of `stage` look
/// at: each of its rows once, with the columns that some check looks at, as `inputs` reads it.
///
/// # Errors
///
/// Stops with why one cannot be read.
pub(super) fn files(
    stage: &Stage<'_, '_>,
    inputs: &RunInputs<'_>,
    named: &BTreeSet<String>,
) -> Result<Files, Stop> {
    let (context, read) = (stage.context, stage.read);
    let files = context.ports.files;
    let mut store = None;
    let mut found = Files::new();
    for table in named.iter().filter(|table| is_raw(table)) {
        let Some(declaration) = read.declaration(table) else {
            continue;
        };
        let query = looked_at(read, declaration)?;
        let described = (&query, &Tables::default());
        let work = computed(context, read, described, inputs, &mut store)?;
        let scratch = stage.cycle.scratch().join(REFERENCED);
        let output = scratch.join(format!("{table}.arrow"));
        let created = files.create_dir_all(&scratch);
        created.map_err(|error| RunError::scratch(&scratch, &error))?;
        let step = StepContext {
            model: table,
            inputs: &BTreeMap::new(),
            output: &output,
            scratch: &scratch,
            cancel: stage.cycle.cancel(),
            raw_snapshot: inputs.store().and_then(|store| store.snapshot),
            session: None,
        };
        work.run(&step).map_err(RunError::Step)?;
        found.insert(table.clone(), output);
    }
    Ok(found)
}

/// The query of the columns of the table of `declaration` that a check of `read` looks at, each of
/// its rows once.
fn looked_at(read: &ReadProject, declaration: &Declaration) -> Result<SqlModel, CycleError> {
    let table = &declaration.name;
    let models = read.models.iter();
    let checks = models.flat_map(|model| &model.declaration.checks);
    let looked = checks.filter_map(|check| check.to.as_ref());
    let looked: BTreeSet<&String> = looked
        .filter(|(other, _)| other == table)
        .flat_map(|(_, columns)| columns)
        .collect();
    let fields = declared(declaration)?;
    let fields = fields.fields().iter();
    let fields = fields.filter(|it| looked.contains(it.name()));
    let output = Schema::new(fields.cloned().collect::<Vec<_>>());
    let columns = output.fields().iter().map(|it| quote_identifier(it.name()));
    let mut declared = declaration.columns.iter();
    Ok(SqlModel {
        sql: sql!(
            "SELECT DISTINCT {columns} FROM {table}",
            columns = SqlText::join(columns.collect::<Vec<_>>(), &sql!(", ")),
            table = quote_identifier(TABLE)
        ),
        shaped: None,
        reads: vec![(TABLE.to_owned(), table.clone())],
        path: None,
        personal: declared.any(|column| column.personal_data == Some(true)),
        output: Arc::new(output),
    })
}
