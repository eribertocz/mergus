//! The `examples` of a model, tried with its own code and without a table of the store
//! (MG-REQ-0660): each input is a file with the rows that the example gives it, the work of the model
//! computes its result from them, and DuckDB says the rows of both as text that can be compared.

mod first;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use arrow::array::{Array, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_contracts::{Told, text};
use mergus_plan::StepFailure;
use mergus_ports::{
    CancelToken, Database, DatabaseLocation, FileSystem, Operation, Place, PortError, PortName,
    Python, SqlText, quote_identifier,
};
use mergus_project::{
    Declaration, Difference, Example, Literal, ReadModel, ReadProject, Row, declared_result,
    difference, row_query,
};

use mergus_quality::Tried;

use super::polars::polars_apart;
use super::{WorkContext, declared};
use crate::run::given_as;
use crate::{
    CycleError, CyclePorts, InPlace, ModelWork, ProjectView, Run, SqlInput, SqlRead, SqlWork,
    StepContext, Stop,
};

pub(super) use first::tried_first;

/// The folder of the work folder that remembers which examples passed.
const PASSED: &str = "examples";

/// The examples of a model, and the work that computes one from files with its rows.
pub(crate) struct Examples<'a> {
    database: &'a dyn Database,
    files: &'a dyn FileSystem,
    declaration: Declaration,
    /// The declaration of the table of each input, by its local name.
    inputs: Vec<(String, Declaration)>,
    work: Box<dyn ModelWork + 'a>,
}

/// What the examples of a model said.
#[derive(Debug)]
pub struct TriedModel {
    /// The model.
    pub model: String,
    /// The path of its declaration.
    pub path: String,
    /// How each one ended, in the order written, or why its code could not compute one.
    pub tried: Result<Vec<Tried>, StepFailure>,
}

/// Tries the examples of each model of `view` among `models`, with `python` for those of Python and
/// without a table of the store (MG-REQ-0660.1), as the run `run.0`, until the token `run.1` is set.
///
/// # Errors
///
/// Stops when it is cancelled, with the diagnostic of a Python model that does not give its declared
/// columns, and when no DuckDB is available or the work folder cannot be used.
pub fn try_examples(
    ports: &CyclePorts<'_>,
    view: &ProjectView,
    python: Option<&dyn Python>,
    run: (&str, &CancelToken),
    models: &BTreeSet<String>,
) -> Result<Vec<TriedModel>, Stop> {
    let read = &view.read;
    let database = ports.needed_database()?;
    let work = ports.work(&read.root, &read.configuration)?;
    let cycle = Run::begin_preview(ports.files, &work, run.0, run.1.clone(), PASSED)?;
    let context = WorkContext {
        ports: ports.clone(),
        database,
        python,
        scratch: cycle.scratch().to_path_buf(),
        work: work.clone(),
    };
    let asked = read.models.iter();
    let asked = asked.filter(|model| models.contains(&model.options.name));
    let mut found = Vec::new();
    for model in asked {
        let Some(examples) = Examples::of(&context, read, model)? else {
            continue;
        };
        let name = &model.options.name;
        let scratch = cycle.scratch().join(name);
        let tried = examples.tried(&StepContext {
            model: name,
            inputs: &BTreeMap::new(),
            output: &scratch,
            scratch: &scratch,
            cancel: run.1,
            raw_snapshot: None,
            session: None,
        });
        if run.1.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        found.push(TriedModel {
            model: name.clone(),
            path: model.declaration.path.clone(),
            tried,
        });
    }
    Ok(found)
}

impl<'a> Examples<'a> {
    /// The examples of `model`; `None` when it has none.
    ///
    /// # Errors
    ///
    /// Fails as [`try_examples`] does.
    pub(crate) fn of(
        context: &WorkContext<'a>,
        project: &ReadProject,
        model: &ReadModel,
    ) -> Result<Option<Self>, Stop> {
        let declaration = &model.declaration;
        if declaration.examples.is_empty() {
            return Ok(None);
        }
        let inputs = inputs_of(project, model)?;
        let inputs: Vec<(String, Declaration)> = inputs
            .into_iter()
            .map(|(local, table)| (local.to_owned(), table.clone()))
            .collect();
        let given = inputs
            .iter()
            .map(|(local, table)| Ok((local.clone(), declared(table)?)));
        let given: BTreeMap<String, SchemaRef> = given.collect::<Result<_, CycleError>>()?;
        let is_python = model.options.path.ends_with(".py");
        let work: Box<dyn ModelWork + 'a> = if is_python {
            Box::new(polars_apart(context, project, model, &given)?)
        } else {
            Box::new(sql_apart(context, model, &given)?)
        };
        Ok(Some(Self {
            database: context.database,
            files: context.ports.files,
            declaration: declaration.clone(),
            inputs,
            work,
        }))
    }

    /// Tries each example, in a folder of its own of the scratch directory of `step`.
    fn tried(&self, step: &StepContext<'_>) -> Result<Vec<Tried>, StepFailure> {
        let examples = self.declaration.examples.iter().enumerate();
        let tried = examples.map(|(at, example)| {
            let folder = step.scratch.join("examples").join(at.to_string());
            let difference = self.difference(example, &folder, step)?;
            Ok(Tried {
                example: example.name.clone(),
                line: example.line,
                difference,
            })
        });
        tried.collect()
    }

    /// How what the code gives for `example` differs from what it expects.
    fn difference(
        &self,
        example: &Example,
        folder: &Path,
        step: &StepContext<'_>,
    ) -> Result<Difference, StepFailure> {
        let failed = |error: PortError| StepFailure {
            name: step.model.to_owned(),
            code: error.code(),
            rule: None,
            message: error.text(),
        };
        self.files.create_dir_all(folder).map_err(failed)?;
        let mut inputs = BTreeMap::new();
        for (local, table) in &self.inputs {
            let path = folder.join(format!("{}.arrow", inputs.len()));
            let given = example.given(local, &table.columns);
            self.write(&given, table, &path).map_err(failed)?;
            inputs.insert(local.clone(), path);
        }
        let output = folder.join(mergus_publish::RESULT);
        let own = StepContext {
            inputs: &inputs,
            output: &output,
            scratch: folder,
            ..*step
        };
        self.work.run(&own)?;
        let given = self.given(&own, &folder.join("rows.arrow"))?;
        let expected = self.expected(example).map_err(failed)?;
        let columns = self.declaration.code_columns();
        Ok(difference(columns, &expected, &given))
    }

    /// Writes the rows of `given`, with the columns of `table`, in the file `path`.
    fn write(&self, given: &Literal, table: &Declaration, path: &Path) -> Result<(), PortError> {
        let place = || {
            Place::new(
                PortName::FileSystem,
                Operation::Write,
                path.display().to_string(),
            )
        };
        let schema = declared(table).map_err(|error| place().failed(error.to_string()))?;
        let batches = self.answer(&given.sql, given)?;
        let file = self.files.create(path)?;
        let mut writer =
            FileWriter::try_new(file, &schema).map_err(|error| place().encoding(&error))?;
        for batch in &batches {
            given_as(batch, &schema)
                .and_then(|batch| writer.write(&batch))
                .map_err(|error| place().encoding(&error))?;
        }
        writer.finish().map_err(|error| place().encoding(&error))
    }

    /// What DuckDB answers to `sql` with the values of `literal`, on its own.
    fn answer(&self, sql: &SqlText, literal: &Literal) -> Result<Vec<RecordBatch>, PortError> {
        let mut connection = self.database.connect(&DatabaseLocation::InMemory)?;
        connection.query_arrow(sql, &literal.values)
    }

    /// The rows that `example` expects.
    fn expected(&self, example: &Example) -> Result<Vec<Row>, PortError> {
        let expected = example.expected(self.declaration.code_columns());
        let written = expected.sql.clone();
        let written = mergus_ports::sql!("({written})", written);
        let rows = row_query(self.declaration.code_columns(), &written);
        let batches = self.answer(&rows, &expected)?;
        Ok(batches.iter().flat_map(rows_of).collect())
    }

    /// The rows of the result of `step`, which DuckDB writes as text in the file `path`.
    fn given(&self, step: &StepContext<'_>, path: &Path) -> Result<Vec<Row>, StepFailure> {
        let result = quote_identifier(mergus_publish::RESULT);
        let output = Schema::new(vec![Field::new("given", DataType::Utf8, true)]);
        let schema = declared(&self.declaration).map_err(|error| StepFailure {
            name: step.model.to_owned(),
            code: None,
            rule: None,
            message: error.text(),
        })?;
        let name = mergus_publish::RESULT.to_owned();
        let told = SqlWork {
            sql: row_query(self.declaration.code_columns(), &result),
            path: None,
            output: Arc::new(output),
            ..apart(
                self.database,
                self.files,
                [(name.clone(), name.clone())],
                |_| Some(schema.clone()),
            )
        };
        told.run(&StepContext {
            inputs: &BTreeMap::from([(name, step.output.to_path_buf())]),
            output: path,
            ..*step
        })?;
        let read = || -> Result<Vec<Row>, PortError> {
            let place = || {
                Place::new(
                    PortName::FileSystem,
                    Operation::Read,
                    path.display().to_string(),
                )
            };
            let reader = FileReader::try_new(self.files.open(path)?, None)
                .map_err(|error| place().decoding(&error))?;
            let mut rows = Vec::new();
            for batch in reader {
                rows.extend(rows_of(&batch.map_err(|error| place().decoding(&error))?));
            }
            Ok(rows)
        };
        read().map_err(|error| StepFailure {
            name: step.model.to_owned(),
            code: error.code(),
            rule: None,
            message: error.text(),
        })
    }
}

/// The local name of each input of `model`, with the declaration of its table.
fn inputs_of<'p>(
    project: &'p ReadProject,
    model: &'p ReadModel,
) -> Result<Vec<(&'p str, &'p Declaration)>, CycleError> {
    let inputs = model.declaration.inputs.iter().map(|input| {
        let table = project.declaration(&input.table);
        let no_table = || CycleError::Internal(text!("cycle-no-model", name = &input.table));
        Ok((input.local.as_str(), table.ok_or_else(no_table)?))
    });
    inputs.collect()
}

/// The rows of `batch`, one text each.
fn rows_of(batch: &RecordBatch) -> Vec<Row> {
    let column = batch.column(0).as_any().downcast_ref::<StringArray>();
    let texts = column
        .into_iter()
        .flat_map(|column| column.iter().flatten());
    texts.filter_map(Row::read).collect()
}

/// The DuckDB work of `model` that reads each input by its local name, from files with the columns
/// of `given`.
fn sql_apart<'a>(
    context: &WorkContext<'a>,
    model: &ReadModel,
    given: &BTreeMap<String, SchemaRef>,
) -> Result<SqlWork<'a>, CycleError> {
    let names = model.query.iter().flat_map(|query| &query.names);
    let names =
        names.flat_map(|(local, names)| names.iter().map(|name| (name.clone(), local.clone())));
    let schema = |local: &str| given.get(local).cloned();
    let own = super::SqlModel::of(model)?;
    Ok(SqlWork {
        sql: declared_result(&model.declaration, &model.code),
        shaped: own.shaped,
        path: own.path,
        output: own.output,
        ..apart(context.database, context.ports.files, names, schema)
    })
}

/// A work that reads files alone: each of `names` is the name that its text reads a table by, and the
/// table, whose columns `schema` says. Its text and its output are still to be given.
fn apart<'a>(
    database: &'a dyn Database,
    files: &'a dyn FileSystem,
    names: impl IntoIterator<Item = (String, String)>,
    schema: impl Fn(&str) -> Option<SchemaRef>,
) -> SqlWork<'a> {
    let (mut reads, mut inputs) = (Vec::new(), BTreeMap::new());
    for (name, table) in names {
        let Some(columns) = schema(&table) else {
            continue;
        };
        inputs.insert(
            table.clone(),
            SqlInput {
                name: table.clone(),
                schema: columns.clone(),
                boundary: None,
            },
        );
        reads.push(SqlRead {
            named: std::collections::BTreeMap::new(),
            name,
            table,
            columns,
        });
    }
    SqlWork {
        database,
        files,
        sql: SqlText::default(),
        shaped: None,
        path: None,
        personal: false,
        reads,
        inputs: inputs.into_values().collect(),
        catalogs: Vec::new(),
        in_place: InPlace::default(),
        output: Arc::new(Schema::empty()),
    }
}
