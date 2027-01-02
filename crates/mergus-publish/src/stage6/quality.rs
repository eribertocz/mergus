//! Step 1 of stage 6 for a run: the `checks` of each gold model whose candidate the run
//! writes, on a DuckDB session where each candidate is a table named after its model
//! (MG-REQ-0811), and the columns of each model that are never empty (MG-REQ-0216.1).

use mergus_contracts::{Text, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mergus_plan::StepFailure;
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, SessionLock,
};
use mergus_project::{ReadModel, ReadProject};
use mergus_quality::{CheckEntry, Gate, Relation, Test, read_checks};

use super::candidate::{self, Rows};
use super::outputs::Outputs;
use super::tables::{PlanTable, Tables};
use super::{INTERNAL, failure};
use crate::{GOLD_STORAGE, TableTests};

/// The result file of each table that tests name, and the files to read it through.
pub(super) type Named<'n> = (&'n dyn FileSystem, &'n BTreeMap<String, PathBuf>);

/// The relation of each table that a session of tests holds, by model.
pub(super) type References = BTreeMap<String, Vec<String>>;

/// Loads on `connection` the rows of each table that `entries` name and that is not in
/// `references`, from its file of `results`, and adds it there (MG-REQ-0803.4).
///
/// # Errors
///
/// Fails with the model whose rows cannot be loaded.
pub(super) fn load_named<'e>(
    connection: &mut dyn DatabaseConnection,
    entries: impl IntoIterator<Item = &'e CheckEntry>,
    (files, results): Named<'_>,
    references: &mut References,
) -> Result<(), (&'e str, PortError)> {
    for model in entries.into_iter().filter_map(named) {
        let (false, Some(path)) = (references.contains_key(model), results.get(model)) else {
            continue;
        };
        candidate::read_file(files, path)
            .and_then(|rows| candidate::load(connection, model, (files, &rows)))
            .map_err(|error| (model, error))?;
        references.insert(model.to_owned(), vec![model.to_owned()]);
    }
    Ok(())
}

/// The table that the check of `entry` looks at besides its own.
pub(super) fn named(entry: &CheckEntry) -> Option<&str> {
    match &entry.check.test {
        Test::Reference { table, .. } => Some(table),
        _ => None,
    }
}

/// Runs the tests of every candidate of `tables` that the run writes, on a session that
/// `cancel` interrupts and that is locked, with nothing allowed, once the candidates are
/// loaded and before the first test query (MG-REQ-0134), and reports each result to `outputs` as it ends, then the samples of
/// the failing rows and the profile of every candidate. When no test blocks, the monitors of
/// every gold table of the plan run last (MG-REQ-0813, MG-REQ-0815, MG-REQ-0817,
/// MG-REQ-0818).
///
/// # Errors
///
/// Fails, naming the model, when its checks cannot be read, its candidate cannot be loaded,
/// its tests cannot run or an output cannot be read or recorded.
pub(super) fn run_tests(
    database: &dyn Database,
    read: &ReadProject,
    tables: &Tables,
    outputs: &Outputs<'_>,
    (cancel, named): (&CancelToken, &Named<'_>),
) -> Result<Gate, StepFailure> {
    let failed = |name: &str, error: PortError| {
        let message = text!(
            "publish-candidate-not-loaded",
            error = error.text::<Text, _>()
        );
        failure(name, GOLD_STORAGE, message)
    };
    let mut connection = database
        .connect(&DatabaseLocation::InMemory)
        .map_err(|error| failed("tests", error))?;
    connection.interrupt_on(cancel);
    let written: Vec<_> = tables
        .planned
        .iter()
        .filter_map(|table| Some((table, table.rows.as_ref()?)))
        .collect();
    let mut references = BTreeMap::new();
    for (table, rows) in &written {
        candidate::load(connection.as_mut(), &table.model, (named.0, rows))
            .map_err(|error| failed(&table.model, error))?;
        references.insert(table.model.clone(), vec![table.model.clone()]);
    }
    let prepared = prepare(read, &written)?;
    let entries = prepared.iter().flat_map(|table| &table.entries);
    load_named(connection.as_mut(), entries, *named, &mut references)
        .map_err(|(model, error)| failed(model, error))?;
    connection
        .lock(&SessionLock::default())
        .map_err(|error| failed("tests", error))?;
    let tests: Vec<_> = prepared
        .iter()
        .map(|table| table.tests(&references))
        .collect();
    let gate = outputs.tests(connection.as_mut(), &tests)?;
    outputs.after_tests(connection.as_mut(), &tables.planned, &written, &gate)?;
    Ok(gate)
}

/// What the tests of one written candidate read.
struct Prepared<'t> {
    model: &'t str,
    name: Vec<String>,
    columns: Vec<String>,
    entries: Vec<CheckEntry>,
    key: &'t [String],
    personal: bool,
    published: Option<i64>,
}

impl Prepared<'_> {
    /// Its tests, on a session that holds the relations `references`.
    fn tests<'p>(&'p self, references: &'p References) -> TableTests<'p> {
        TableTests {
            model: self.model,
            relation: Relation {
                name: &self.name,
                columns: &self.columns,
                references,
            },
            checks: &self.entries,
            key: self.key,
            personal: self.personal,
            published_rows: self.published,
        }
    }
}

/// The tests of each written candidate that has `checks`.
///
/// # Errors
///
/// Fails, naming the model, when its checks cannot be read.
fn prepare<'t>(
    read: &'t ReadProject,
    written: &[(&'t PlanTable, &'t Rows)],
) -> Result<Vec<Prepared<'t>>, StepFailure> {
    let mut prepared = Vec::new();
    for (table, rows) in written {
        let Some(model) = model_of(read, &table.model) else {
            continue;
        };
        let entries = checks(model)?;
        if entries.is_empty() {
            continue;
        }
        prepared.push(Prepared {
            model: table.model.as_str(),
            name: vec![table.model.clone()],
            columns: rows.columns(),
            entries,
            key: key(model),
            personal: read.is_personal(model),
            published: table.previous.as_ref().and_then(|entry| entry.row_count),
        });
    }
    Ok(prepared)
}

/// The model `name` of `read`.
pub(super) fn model_of<'r>(read: &'r ReadProject, name: &str) -> Option<&'r ReadModel> {
    read.models.iter().find(|model| model.options.name == name)
}

/// The checks of `model`.
///
/// # Errors
///
/// Fails, naming it, when they cannot be read; stage 1 already rejected invalid ones.
pub(super) fn checks(model: &ReadModel) -> Result<Vec<CheckEntry>, StepFailure> {
    read_checks(&model.declaration, &model.options).map_err(|errors| {
        let message = text!("publish-invalid-checks", count = errors.len());
        failure(&model.options.name, INTERNAL, message)
    })
}

/// The columns that identify a row of `model`; none when it promises none.
pub(super) fn key(model: &ReadModel) -> &[String] {
    model.declaration.key.as_deref().unwrap_or_default()
}

/// The columns that no row of `entries`, the checks of a table that is published, leaves empty
/// (MG-REQ-0216.1).
pub(super) fn not_null(entries: &[CheckEntry]) -> BTreeSet<String> {
    let columns = entries.iter().filter_map(|entry| match &entry.check.test {
        Test::Required { column } => Some(column.clone()),
        _ => None,
    });
    columns.collect()
}
