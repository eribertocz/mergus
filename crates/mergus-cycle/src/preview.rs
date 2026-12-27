//! The preview of a step (MG-REQ-0680): the steps of a `.sql` model as models of their own, so
//! that a run cycle plans, computes and keeps each one, and the rows of a kept result read a
//! page at a time as DuckDB writes them.

// size: the steps of a model as models, and the reader of their results, both of one command

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::{DataType, FieldRef, SchemaRef, TimeUnit};
use arrow::error::ArrowError;
use arrow::ipc::reader::FileReader;
use mergus_contracts::hash::sha256_hex;
use mergus_engine_duckdb::column_type;
use mergus_load::RAW_ALIAS;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, Operation, Place, PortError,
    PortName, ResultColumn, SqlParser, SqlText, message, quote_identifier, sql,
};
use mergus_project::{ModelOptions, Publication, ReadModel, WrittenStep};
use serde_json::Value;

use crate::{COMPLETE, model_code};

mod parameters;
mod step;

pub use parameters::MERGUS;
pub use step::{PreviewedStep, StepRequest, preview_step};

/// The table a page is read back from.
const PAGE: &str = "page";

/// The steps of a `.sql` model, each a query of its own.
///
/// A step whose result crosses between models exactly is one model, which the steps after it
/// read by its name. Another one is held: its text is written into each step that reads it, so
/// its values never leave the engine and are computed again from the last kept step before it.
pub struct StepModels<'a> {
    model: &'a ReadModel,
    steps: &'a [WrittenStep],
    /// What each step reads, by position.
    reads: Vec<Reads>,
    /// The positions of the held steps.
    held: BTreeSet<usize>,
}

/// What the text of a step names.
#[derive(Clone, Debug, Default)]
struct Reads {
    /// The positions of the earlier steps it reads.
    steps: BTreeSet<usize>,
    /// The models and raw tables it reads.
    inputs: BTreeSet<String>,
}

impl<'a> StepModels<'a> {
    /// The steps `steps` of `model`, their texts parsed by `parser`.
    ///
    /// # Errors
    ///
    /// Fails when the parser fails, or returns a tree that is not JSON.
    pub fn new(
        model: &'a ReadModel,
        steps: &'a [WrittenStep],
        parser: &dyn SqlParser,
    ) -> Result<Self, PortError> {
        let mut reads = Vec::with_capacity(steps.len());
        for (position, step) in steps.iter().enumerate() {
            let tree: Value =
                serde_json::from_str(&parser.parse(&step.text)?).map_err(|error| {
                    Place::new(PortName::SqlParser, Operation::Parse, step.name.clone())
                        .failed(message!("cycle-its-tree-not-json", error))
                })?;
            let mut named = BTreeSet::new();
            tables(&tree, &mut named);
            reads.push(resolved(model, &steps[..position], &named));
        }
        Ok(Self {
            model,
            steps,
            reads,
            held: BTreeSet::new(),
        })
    }

    /// Holds the step at `position`, whose result a run cannot carry between models.
    pub fn hold(&mut self, position: usize) {
        self.held.insert(position);
    }

    /// The positions of the step at `position` and of every step before it that it reads,
    /// directly or through others.
    #[must_use]
    pub fn up_to(&self, position: usize) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        let mut pending = vec![position];
        while let Some(next) = pending.pop() {
            if found.insert(next)
                && let Some(reads) = self.reads.get(next)
            {
                pending.extend(&reads.steps);
            }
        }
        found
    }

    /// The step at `position` as a model: named after the step, or like its model when it is
    /// the last one. `None` when there is no such step.
    ///
    /// # Errors
    ///
    /// Fails when `parser` fails.
    pub fn at(
        &self,
        position: usize,
        parser: &dyn SqlParser,
    ) -> Result<Option<ReadModel>, PortError> {
        let Some(step) = self.steps.get(position) else {
            return Ok(None);
        };
        let inline = self.inline(position);
        let code = composed(self.steps, &inline, step);
        let last = position + 1 == self.steps.len();
        let name = if last {
            &self.model.options.name
        } else {
            &step.name
        };
        // Its options say how a run refreshes and publishes the model: a preview does neither.
        let model = ReadModel {
            options: ModelOptions {
                name: name.clone(),
                path: self.model.options.path.clone(),
                publication: Publication::Intermediate,
                options: BTreeMap::new(),
            },
            identifier: self.model.identifier.clone(),
            definition_code: model_code(parser, &self.model.options.path, &code)?,
            code,
            inputs: self.inputs(position, &inline),
            parameters: self.model.parameters.clone(),
            macros: self.model.macros.clone(),
            tests: Vec::new(),
        };
        Ok(Some(model))
    }

    /// The held steps the step at `position` reads, directly or through held steps only.
    fn inline(&self, position: usize) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        let mut pending = vec![position];
        while let Some(next) = pending.pop() {
            let read = self.reads.get(next).into_iter().flat_map(|r| &r.steps);
            for step in read.filter(|step| self.held.contains(step)) {
                if found.insert(*step) {
                    pending.push(*step);
                }
            }
        }
        found
    }

    /// The names the step at `position` reads once the steps `inline` are written into it.
    fn inputs(&self, position: usize, inline: &BTreeSet<usize>) -> Vec<String> {
        let mut found = BTreeSet::new();
        for reads in inline
            .iter()
            .chain([&position])
            .filter_map(|at| self.reads.get(*at))
        {
            found.extend(reads.inputs.iter().cloned());
            let kept = reads.steps.iter().filter(|step| !inline.contains(step));
            found.extend(kept.filter_map(|at| Some(self.steps.get(*at)?.name.clone())));
        }
        found.into_iter().collect()
    }
}

/// `model`, its fingerprint also over `salt`: what its result depends on that its text does not
/// say, such as the text of the macros and the values of its parameters.
#[must_use]
pub fn salted(model: ReadModel, salt: &[String]) -> ReadModel {
    if salt.is_empty() {
        return model;
    }
    let hash = sha256_hex(salt.join("\0").as_bytes());
    ReadModel {
        definition_code: format!("{}\n{hash}", model.definition_code),
        ..model
    }
}

/// Adds to `found` the name of each table `tree` names, lowercase, with its schema.
fn tables(tree: &Value, found: &mut BTreeSet<(String, String)>) {
    match tree {
        Value::Object(node) => {
            let text = |key: &str| {
                let text = node.get(key).and_then(Value::as_str);
                text.unwrap_or_default().to_lowercase()
            };
            let table = text("table_name");
            if !table.is_empty() {
                found.insert((text("schema_name"), table));
            }
            node.values().for_each(|value| tables(value, found));
        }
        Value::Array(items) => items.iter().for_each(|item| tables(item, found)),
        _ => {}
    }
}

/// What the names `named` of a step of `model` are: one of the steps `earlier`, else one of the
/// references of the model (MG-REQ-0676.1). A name that is neither is a table expression of the
/// step's own.
fn resolved(
    model: &ReadModel,
    earlier: &[WrittenStep],
    named: &BTreeSet<(String, String)>,
) -> Reads {
    let mut reads = Reads::default();
    for (schema, table) in named {
        let step = earlier
            .iter()
            .position(|step| step.name.to_lowercase() == *table);
        if let (true, Some(step)) = (schema.is_empty(), step) {
            reads.steps.insert(step);
            continue;
        }
        let raw = format!("{RAW_ALIAS}.{table}");
        let input = model.inputs.iter().find(|input| {
            let input = input.to_lowercase();
            input == raw || (schema.is_empty() && input == *table)
        });
        reads.inputs.extend(input.cloned());
    }
    reads
}

/// The query of `step`, with the steps of `steps` at the positions `inline` before it.
fn composed(steps: &[WrittenStep], inline: &BTreeSet<usize>, step: &WrittenStep) -> String {
    let columns = |step: &WrittenStep| match step.header.columns.as_slice() {
        [] => sql!(""),
        columns => sql!("({names})", names = SqlText::external(columns.join(", "))),
    };
    let held: Vec<SqlText> = inline
        .iter()
        .filter_map(|position| steps.get(*position))
        .map(|held| {
            sql!(
                "{name}{columns} AS (\n{text}\n)",
                name = quote_identifier(&held.name),
                columns = columns(held),
                text = SqlText::external(&held.text)
            )
        })
        .collect();
    if held.is_empty() && step.header.columns.is_empty() {
        return step.text.clone();
    }
    let with = match held.as_slice() {
        [] => sql!(""),
        held => sql!("WITH {held}\n", held = SqlText::join(held, &sql!(",\n"))),
    };
    let query = sql!(
        "{with}SELECT * FROM (\n{text}\n) AS {name}{columns}",
        with,
        text = SqlText::external(&step.text),
        name = quote_identifier(&step.name),
        columns = columns(step)
    );
    query.into()
}

/// `model`, whose result has `columns`, with each column whose type a run cannot carry, by
/// `carried`, as the engine writes it.
///
/// # Errors
///
/// Fails when `parser` fails.
pub fn as_text(
    model: &ReadModel,
    columns: &[ResultColumn],
    carried: &dyn Fn(&ResultColumn) -> bool,
    parser: &dyn SqlParser,
) -> Result<ReadModel, PortError> {
    // Two columns can have one name: each is read by its position.
    let positions: Vec<SqlText> = (0..columns.len())
        .map(|position| quote_identifier(&format!("c{position}")))
        .collect();
    let read = positions.iter().zip(columns).map(|(position, column)| {
        let name = quote_identifier(&column.name);
        match carried(column) {
            true => sql!("{position} AS {name}", position, name),
            false => sql!("CAST({position} AS VARCHAR) AS {name}", position, name),
        }
    });
    let step = quote_identifier("step");
    let code: String = sql!(
        "SELECT {read} FROM (\n{model}\n) AS {step}({positions})",
        read = SqlText::join(read, &sql!(", ")),
        model = SqlText::external(&model.code),
        step,
        positions = SqlText::join(&positions, &sql!(", "))
    )
    .into();
    Ok(ReadModel {
        definition_code: model_code(parser, &model.options.path, &code)?,
        code,
        ..model.clone()
    })
}

/// Rows of a result, as DuckDB writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// Every column, with its DuckDB type.
    pub columns: Vec<ResultColumn>,
    /// The rows of the page; `None` for `NULL`.
    pub rows: Vec<Vec<Option<String>>>,
    /// The number of rows of the whole result.
    pub row_count: u64,
}

/// Reads `limit` rows of the Arrow IPC file `result`, from the row `offset`, one batch in
/// memory at a time and none after the last one asked for (MG-REQ-0680.1); `database` writes
/// each value as text.
///
/// # Errors
///
/// Fails when the file cannot be read, or the database refuses a value.
pub fn read_page(
    database: &dyn Database,
    files: &dyn FileSystem,
    result: &Path,
    (offset, limit): (u64, u64),
) -> Result<Page, PortError> {
    let place = Place::new(
        PortName::FileSystem,
        Operation::Read,
        result.display().to_string(),
    );
    let failed = |error: ArrowError| place.clone().decoding(&error);
    let reader = FileReader::try_new(files.open(result)?, None).map_err(failed)?;
    let schema = reader.schema();
    let recorded = recorded_rows(files, result);
    let mut session = page_session(database, &schema)?;
    let (mut seen, mut left) = (0_u64, limit);
    for batch in reader {
        if left == 0 && recorded.is_some() {
            break;
        }
        let batch = batch.map_err(failed)?;
        let rows = as_u64(batch.num_rows());
        let from = offset.saturating_sub(seen).min(rows);
        let taken = (rows - from).min(left);
        let slice = batch.slice(as_usize(from), as_usize(taken));
        session.append_arrow(
            PAGE,
            &positional(&slice).map_err(|error| place.failed(error))?,
        )?;
        left -= taken;
        seen = seen.saturating_add(rows);
    }
    page_text(session.as_mut(), &schema, recorded.unwrap_or(seen))
}

/// The rows the candidate of `result` says it has; `None` for a file that is not one.
fn recorded_rows(files: &dyn FileSystem, result: &Path) -> Option<u64> {
    let document = files.read(&result.with_file_name(COMPLETE)).ok()?;
    let document: Value = serde_json::from_slice(&document).ok()?;
    document.get("rows")?.as_u64()
}

/// A session with an empty table of the columns of `schema`, each named by its position.
fn page_session(
    database: &dyn Database,
    schema: &SchemaRef,
) -> Result<Box<dyn DatabaseConnection>, PortError> {
    let columns = (schema.fields().iter().enumerate()).map(|(position, field)| {
        let name = quote_identifier(&format!("c{position}"));
        sql!(
            "{name} {data_type}",
            name,
            data_type = engine_type(&plain(field.data_type()))
        )
    });
    let mut session = database.connect(&DatabaseLocation::InMemory)?;
    let create = sql!(
        "CREATE TABLE {page} ({columns})",
        page = quote_identifier(PAGE),
        columns = SqlText::join(columns, &sql!(", "))
    );
    session.execute(&create, &[])?;
    Ok(session)
}

/// `batch`, its columns named by their position and in their [`plain`] types, for the table of
/// [`page_session`].
fn positional(batch: &RecordBatch) -> Result<RecordBatch, ArrowError> {
    let mut columns = Vec::with_capacity(batch.num_columns());
    for (position, column) in batch.columns().iter().enumerate() {
        let column = cast(column, &plain(column.data_type()))?;
        columns.push((format!("c{position}"), column, true));
    }
    RecordBatch::try_from_iter_with_nullable(columns)
}

/// The page `session` holds, of a result of `row_count` rows: its columns under the names of
/// `schema`, and its rows as text.
fn page_text(
    session: &mut dyn DatabaseConnection,
    schema: &SchemaRef,
    row_count: u64,
) -> Result<Page, PortError> {
    let page = quote_identifier(PAGE);
    let described = session.describe(&sql!("SELECT * FROM {page}", page), &[])?;
    let columns: Vec<ResultColumn> = described
        .into_iter()
        .zip(schema.fields())
        .map(|(column, field)| ResultColumn {
            name: field.name().clone(),
            data_type: column.data_type,
        })
        .collect();
    let texts = (0..columns.len()).map(|position| {
        let column = quote_identifier(&format!("c{position}"));
        sql!("CAST({column} AS VARCHAR) AS {column}", column)
    });
    let query = sql!(
        "SELECT {texts} FROM {page} ORDER BY rowid",
        texts = SqlText::join(texts, &sql!(", ")),
        page
    );
    let mut rows = Vec::new();
    for batch in session.query_arrow(&query, &[])? {
        for row in 0..batch.num_rows() {
            let cells = batch.columns().iter().map(|column| cell(column, row));
            rows.push(cells.collect());
        }
    }
    Ok(Page {
        columns,
        rows,
        row_count,
    })
}

/// The text of the `row` of `column`; `None` for `NULL`.
fn cell(column: &dyn Array, row: usize) -> Option<String> {
    let texts = column.as_string_opt::<i32>()?;
    (!texts.is_null(row)).then(|| texts.value(row).to_owned())
}

/// The type a value of `data_type` is given to DuckDB as: the same value in the one form of its
/// kind, and as Arrow writes it when DuckDB has no such type.
fn plain(data_type: &DataType) -> DataType {
    let item = |field: &FieldRef| {
        let item = field.as_ref().clone().with_nullable(true);
        Arc::new(item.with_data_type(plain(field.data_type())))
    };
    match data_type {
        other if column_type(other).is_ok() => other.clone(),
        // An instant DuckDB has no type for, in seconds or milliseconds.
        DataType::Timestamp(_, zone) => DataType::Timestamp(TimeUnit::Microsecond, zone.clone()),
        DataType::Time32(_) | DataType::Time64(_) => DataType::Time64(TimeUnit::Microsecond),
        DataType::Null => DataType::Int32,
        DataType::List(field)
        | DataType::LargeList(field)
        | DataType::ListView(field)
        | DataType::FixedSizeList(field, _) => DataType::List(item(field)),
        DataType::Struct(fields) => DataType::Struct(fields.iter().map(item).collect()),
        _ => DataType::Utf8,
    }
}

/// The DuckDB type of a [`plain`] type.
fn engine_type(data_type: &DataType) -> SqlText {
    match data_type {
        DataType::List(item) => sql!("{item}[]", item = engine_type(item.data_type())),
        DataType::Struct(fields) => {
            let fields = fields.iter().map(|field| {
                sql!(
                    "{name} {data_type}",
                    name = quote_identifier(field.name()),
                    data_type = engine_type(field.data_type())
                )
            });
            sql!(
                "STRUCT({fields})",
                fields = SqlText::join(fields, &sql!(", "))
            )
        }
        other => column_type(other).unwrap_or_else(|_| sql!("VARCHAR")),
    }
}

fn as_u64(rows: usize) -> u64 {
    u64::try_from(rows).unwrap_or(u64::MAX)
}

fn as_usize(rows: u64) -> usize {
    usize::try_from(rows).unwrap_or(usize::MAX)
}
