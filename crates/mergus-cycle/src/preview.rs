//! The preview of a step (MG-REQ-0680): the steps of a `.sql` model as models of their own, so
//! that a run cycle plans, computes and keeps each one, and the rows of a kept result read a
//! page at a time as DuckDB writes them.

// size: the steps of a model as models, and the reader of their results, both of one command

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, FieldRef, Schema, SchemaRef, TimeUnit};
use arrow::error::ArrowError;
use arrow::ipc::reader::FileReader;
use mergus_contracts::hash::sha256_hex;
use mergus_plan::{lf_text, sql_code};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, Operation, Place, PortError,
    PortName, ResultColumn, SqlParser, SqlText, message, quote_identifier, sql, types,
};
use mergus_project::{
    Input, ModelOptions, Query, ReadModel, SqlSteps, WithNames, WrittenStep, comparable,
    is_one_with,
};
use serde_json::Value;

use crate::COMPLETE;

mod step;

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
    /// The local names of the inputs it reads.
    inputs: BTreeSet<String>,
    /// Whether it has a part that is repeated, which reads it, as one of a `WITH RECURSIVE` can.
    itself: bool,
    /// Whether only its data say its columns.
    shaped_by_data: bool,
}

impl<'a> StepModels<'a> {
    /// The steps `steps` of `model`, their texts parsed by `parser`.
    ///
    /// # Errors
    ///
    /// Fails when the parser fails, or returns a tree that is not JSON.
    pub fn new(
        model: &'a ReadModel,
        steps: &'a SqlSteps,
        parser: &dyn SqlParser,
    ) -> Result<Self, PortError> {
        let mut reads = Vec::with_capacity(steps.steps.len());
        for (position, step) in steps.steps.iter().enumerate() {
            let can_repeat = steps.recursive && !step.name.is_empty();
            let text = match can_repeat {
                true => alone(step),
                false => step.text.clone(),
            };
            // DuckDB gives no tree of a `PIVOT` without values: the step then reads all it can.
            let tree = tree(parser, &text)?;
            let named = tree.as_ref().map(|tree| {
                let mut named = BTreeSet::new();
                tables(tree, &mut WithNames::default(), &mut named);
                named
            });
            let reads_of = resolved(model, &steps.steps[..position], named.as_ref());
            reads.push(Reads {
                itself: can_repeat && tree.as_ref().is_some_and(is_repeated),
                ..reads_of
            });
        }
        Ok(Self {
            model,
            steps: &steps.steps,
            reads,
            held: BTreeSet::new(),
        })
    }

    /// Holds the step at `position`, whose result a run cannot carry between models.
    pub fn hold(&mut self, position: usize) {
        self.held.insert(position);
    }

    /// Whether only the data say the columns of the step at `position`.
    #[must_use]
    pub fn is_shaped_by_data(&self, position: usize) -> bool {
        let mut read = self.inline(position);
        read.insert(position);
        let mut reads = read.iter().filter_map(|at| self.reads.get(*at));
        reads.any(|reads| reads.shaped_by_data)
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
    /// the last one. It reads the inputs of its model by their local names, and the steps before
    /// it by theirs. `None` when there is no such step.
    ///
    /// # Errors
    ///
    /// Fails when `parser` fails, or returns a tree that is not JSON.
    pub fn at(
        &self,
        position: usize,
        parser: &dyn SqlParser,
    ) -> Result<Option<ReadModel>, PortError> {
        let Some(step) = self.steps.get(position) else {
            return Ok(None);
        };
        let inline = self.inline(position);
        let last = position + 1 == self.steps.len();
        let name = if last {
            &self.model.options.name
        } else {
            &step.name
        };
        let inputs = self.inputs(position, &inline);
        // It is a table of its own, which says nothing of its columns: they are described.
        let declaration = self.model.declaration.of_step(name, inputs);
        let names = |input: &Input| (input.local.clone(), self.spelled(input));
        let query = Query {
            names: declaration.inputs.iter().map(names).collect(),
            shaped_by_data: false,
            tree: Value::Null,
        };
        let code = self.composed(&inline, position, step);
        // Its options say how a run refreshes and publishes the model: a preview does neither.
        Ok(Some(ReadModel {
            options: ModelOptions {
                name: name.clone(),
                path: self.model.options.path.clone(),
                options: BTreeMap::new(),
            },
            identifier: self.model.identifier.clone(),
            definition_code: definition(parser, &code)?,
            inputs: declaration
                .inputs
                .iter()
                .map(|input| input.table.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            query: Some(query),
            declaration,
            code,
            tests: Vec::new(),
        }))
    }

    /// The ways the model writes the name of `input`; a step has the one its `WITH` gives it.
    fn spelled(&self, input: &Input) -> BTreeSet<String> {
        let query = self.model.query.as_ref();
        let names = query.and_then(|query| query.names.get(&input.local));
        let is_table = |own: &Input| own.local == input.local && own.table == input.table;
        match names.filter(|_| self.model.declaration.inputs.iter().any(is_table)) {
            Some(names) => names.clone(),
            None => BTreeSet::from([input.local.clone()]),
        }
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

    /// What the step at `position` reads once the steps `inline` are written into it.
    fn inputs(&self, position: usize, inline: &BTreeSet<usize>) -> Vec<Input> {
        let mut found: BTreeMap<String, Input> = BTreeMap::new();
        for reads in inline
            .iter()
            .chain([&position])
            .filter_map(|at| self.reads.get(*at))
        {
            let own = self.model.declaration.inputs.iter();
            let own = own.filter(|input| reads.inputs.contains(&input.local));
            found.extend(own.map(|input| (input.local.clone(), input.clone())));
            let kept = reads.steps.iter().filter(|step| !inline.contains(step));
            for step in kept.filter_map(|at| self.steps.get(*at)) {
                let input = Input {
                    local: step.name.clone(),
                    table: step.name.clone(),
                    line: 1,
                    part: None,
                };
                found.insert(step.name.clone(), input);
            }
        }
        found.into_values().collect()
    }

    /// The query of `step`, at `position`, with the steps at the positions `inline` before it.
    fn composed(&self, inline: &BTreeSet<usize>, position: usize, step: &WrittenStep) -> String {
        let itself = |at: &usize| self.reads.get(*at).is_some_and(|reads| reads.itself);
        // A step that reads itself is one of the `WITH` of its own query.
        let mut held = inline.clone();
        held.extend(Some(position).filter(itself));
        if held.is_empty() && step.header.columns.is_empty() {
            return step.text.clone();
        }
        let recursive = match held.iter().any(itself) {
            true => sql!("RECURSIVE "),
            false => sql!(""),
        };
        let texts = held
            .iter()
            .filter_map(|at| self.steps.get(*at))
            .map(|held| {
                sql!(
                    "{name}{columns} AS (\n{text}\n)",
                    name = quote_identifier(&held.name),
                    columns = columns(held),
                    text = SqlText::external(&held.text)
                )
            });
        let texts: Vec<SqlText> = texts.collect();
        let with = match texts.as_slice() {
            [] => sql!(""),
            texts => sql!(
                "WITH {recursive}{texts}\n",
                recursive,
                texts = SqlText::join(texts, &sql!(",\n"))
            ),
        };
        // The final query of a model has no name.
        let name = match step.name.as_str() {
            "" => quote_identifier("query"),
            name => quote_identifier(name),
        };
        let query = if held.contains(&position) {
            sql!("{with}SELECT * FROM {name}", with, name)
        } else {
            sql!(
                "{with}SELECT * FROM (\n{text}\n) AS {name}{columns}",
                with,
                text = SqlText::external(&step.text),
                name,
                columns = columns(step)
            )
        };
        query.into()
    }
}

/// The tree that `parser` makes of the query `text`; `None` when it makes none of it.
fn tree(parser: &dyn SqlParser, text: &str) -> Result<Option<Value>, PortError> {
    let tree: Value = serde_json::from_str(&parser.parse(text)?).map_err(|error| {
        Place::new(PortName::SqlParser, Operation::Parse, "step")
            .failed(message!("cycle-its-tree-not-json", error))
    })?;
    let is_read = tree.get("error").and_then(Value::as_bool) == Some(false);
    Ok(is_read.then_some(tree))
}

/// What the fingerprint of the query `code` takes of it, as that of a model.
fn definition(parser: &dyn SqlParser, code: &str) -> Result<String, PortError> {
    Ok(tree(parser, code)?.map_or_else(|| lf_text(code), |tree| sql_code(&tree)))
}

/// The names that the `WITH` of `step` gives its columns, in parentheses.
fn columns(step: &WrittenStep) -> SqlText {
    match step.header.columns.as_slice() {
        [] => sql!(""),
        columns => sql!("({names})", names = SqlText::external(columns.join(", "))),
    }
}

/// `model`, its fingerprint also over `salt`: what its result depends on that its text does not
/// say, such as the step shown of a file.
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

/// `step`, one of a `WITH RECURSIVE`, as the only one of a query: DuckDB then says which part of it
/// is repeated.
fn alone(step: &WrittenStep) -> String {
    let query = sql!(
        "WITH RECURSIVE {name} AS (\n{text}\n) SELECT 1",
        name = quote_identifier(&step.name),
        text = SqlText::external(&step.text)
    );
    query.into()
}

/// Whether `tree`, that of a step [`alone`], has a part that is repeated.
fn is_repeated(tree: &Value) -> bool {
    let step = tree.pointer("/statements/0/node/cte_map/map/0/value/query_node/type");
    step.and_then(Value::as_str) == Some("RECURSIVE_CTE_NODE")
}

/// Adds to `found` the name of each table that `tree` reads without a schema, but for those that a
/// `WITH` of its own gives. `visible` has the names of the `WITH` around it.
fn tables(tree: &Value, visible: &mut WithNames, found: &mut BTreeSet<String>) {
    match tree {
        Value::Object(node) => {
            let text = |key: &str| node.get(key).and_then(Value::as_str).unwrap_or_default();
            let table = text("table_name");
            if !table.is_empty() && text("schema_name").is_empty() && !visible.give(table) {
                found.insert(table.to_owned());
            }
            visible.each(node, |visible, _, part| tables(part, visible, found));
        }
        Value::Array(items) => items.iter().for_each(|item| tables(item, visible, found)),
        _ => {}
    }
}

/// What the names `named` of a step of `model` are: one of the steps `earlier`, or else an input.
/// Without `named` nothing says what it reads: it may be everything.
fn resolved(model: &ReadModel, earlier: &[WrittenStep], named: Option<&BTreeSet<String>>) -> Reads {
    let is_step = |name: &str| earlier.iter().any(|step| is_one_with(&step.name, name));
    let is_read = |step: &WrittenStep| {
        named.is_none_or(|named| named.iter().any(|name| is_one_with(&step.name, name)))
    };
    let steps = earlier.iter().enumerate();
    let steps = steps.filter(|(_, step)| is_read(step));
    let read: Option<BTreeSet<String>> = named.map(|named| {
        let others = named.iter().filter(|name| !is_step(name));
        others.map(|name| comparable(name)).collect()
    });
    let inputs = model.declaration.inputs.iter().map(|input| &input.local);
    let inputs = inputs.filter(|local| match &read {
        Some(read) => read.contains(&comparable(local)),
        None => !is_step(local),
    });
    Reads {
        inputs: inputs.cloned().collect(),
        steps: steps.map(|(position, _)| position).collect(),
        itself: false,
        shaped_by_data: named.is_none(),
    }
}

/// `model`, whose result has `columns`, with each column whose type a run cannot carry, by
/// `carried`, as the engine writes it.
///
/// # Errors
///
/// Fails when `parser` fails, or returns a tree that is not JSON.
pub fn as_text(
    model: &ReadModel,
    columns: &[ResultColumn],
    carried: &dyn Fn(&ResultColumn) -> bool,
    parser: &dyn SqlParser,
) -> Result<ReadModel, PortError> {
    let sql = SqlText::external(&model.code);
    let code: String = carried_text(&sql, columns, carried).into();
    Ok(ReadModel {
        definition_code: definition(parser, &code)?,
        code,
        ..model.clone()
    })
}

/// Whether the values of `column` leave the engine exactly, so that its step can be kept.
pub(crate) fn crosses(column: &ResultColumn) -> bool {
    types::field(&column.name, &column.data_type).is_some()
}

/// The query that gives the result of `sql`, whose columns are `given`, with the values that a run
/// cannot carry as text, and its columns.
pub(crate) fn carried_result(sql: &SqlText, given: &[ResultColumn]) -> (SqlText, SchemaRef) {
    let fields = given.iter().map(|column| {
        let text = || Field::new(&column.name, DataType::Utf8, true);
        types::field(&column.name, &column.data_type).unwrap_or_else(text)
    });
    let schema = Schema::new(fields.collect::<Vec<_>>());
    (carried_text(sql, given, &crosses), Arc::new(schema))
}

/// The query that gives the result of `sql`, whose columns are `columns`, with each one that is not
/// `carried` as the engine writes it.
fn carried_text(
    sql: &SqlText,
    columns: &[ResultColumn],
    carried: &dyn Fn(&ResultColumn) -> bool,
) -> SqlText {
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
    sql!(
        "SELECT {read} FROM (\n{sql}\n) AS {step}({positions})",
        read = SqlText::join(read, &sql!(", ")),
        sql,
        step,
        positions = SqlText::join(&positions, &sql!(", "))
    )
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
            data_type = engine_type(&plain(field))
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
    let schema = batch.schema();
    let given = batch.columns().iter().zip(schema.fields());
    for (position, (column, field)) in given.enumerate() {
        let column = cast(column, plain(field).data_type())?;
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

/// `field` with the type its values are given to DuckDB as: the same value in the one form of its
/// kind, and as Arrow writes it when DuckDB has no such type.
fn plain(field: &Field) -> Field {
    if types::duckdb_type(field).is_some() {
        return field.clone();
    }
    let item = |field: &FieldRef| Arc::new(plain(field).with_nullable(true));
    let data_type = match field.data_type() {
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
    };
    field.clone().with_data_type(data_type)
}

/// The DuckDB type of a [`plain`] field.
fn engine_type(field: &Field) -> SqlText {
    types::duckdb_type(field).unwrap_or_else(|| sql!("VARCHAR"))
}

fn as_u64(rows: usize) -> u64 {
    u64::try_from(rows).unwrap_or(u64::MAX)
}

fn as_usize(rows: u64) -> usize {
    usize::try_from(rows).unwrap_or(usize::MAX)
}
