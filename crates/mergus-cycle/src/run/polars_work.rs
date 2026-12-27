//! The work of a `.py` model whose steps Polars runs, through `mergus-engine-polars`: one child
//! process per model, in its own fresh directory under the model's scratch directory, at the
//! `subprocess` level, with the allowlisted environment the interpreter was located with
//! (MG-REQ-0679, MG-REQ-0688). Its inputs are read from the result files of the models before
//! it, or, for raw, a seed or a table read in place, streamed out of a DuckDB session of their
//! own ([`super::raw_rows`]), and its result is written under its stored names (MG-REQ-0639), a batch at a time.

use mergus_contracts::{Text, Told, text};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, RecordBatch, make_array};
use arrow::datatypes::{DataType, Field, Fields, Schema, SchemaRef};
use arrow::error::ArrowError;
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_engine_polars::PolarsError;
use mergus_engine_polars::{Input, Output, Rows, execute_model, plan_model};
/// A `.py` model of Polars steps, and what they read.
pub use mergus_engine_polars::{
    Model as PolarsModel, Parameter as PolarsParameter, Source as PolarsSource, Step as PolarsStep,
};
use mergus_plan::{StepFailure, stored_names};
use mergus_ports::{
    CancelToken, FileSystem, Operation, Place, PortError, PortName, Python, message,
};

use super::raw_rows::{Failed, RawRows};
use super::{ModelWork, SqlWork, StepContext};

/// A `.py` model of Polars steps, run by [`execute_model`] in one child.
pub struct PolarsWork<'a> {
    /// The interpreter, located once per run with the allowlisted environment.
    pub python: &'a dyn Python,
    /// The file system of the model's files.
    pub files: &'a dyn FileSystem,
    /// The model.
    pub model: PolarsModel,
    /// The schema of each input it reads, by name: a model, or a table of [`Self::raw`].
    pub schemas: BTreeMap<String, SchemaRef>,
    /// The segment that reads each raw table, seed or table read in place among its inputs,
    /// by name: DuckDB alone reads the stores (MG-REQ-0679). None of its rows is written to
    /// a file: they stream to the child as it asks for them.
    pub raw: BTreeMap<String, SqlWork<'a>>,
}

impl PolarsWork<'_> {
    /// The name of the step whose result is that of the model.
    #[must_use]
    pub fn result(&self) -> &str {
        let last = self.model.steps.last();
        last.map_or(&self.model.name, |step| &step.name)
    }

    /// Plans the model against the schemas of its inputs, in a fresh directory under
    /// `work_dir`, and returns the schema of the result (MG-REQ-0679.2). Planning comes before
    /// stage 5, which alone checks the run's token (MG-REQ-0708.1): it is not cancelled.
    ///
    /// # Errors
    ///
    /// Fails with the [`StepFailure`] of the engine.
    pub fn describe(&self, work_dir: &Path) -> Result<SchemaRef, StepFailure> {
        plan_model(
            self.python,
            self.files,
            &self.model,
            &self.schemas,
            work_dir,
            &CancelToken::new(),
        )
        .map(|planned| planned.schema)
        .map_err(|error| self.failure(&error))
    }

    fn failure(&self, error: &PolarsError) -> StepFailure {
        StepFailure {
            name: self.model.name.clone(),
            code: error.code(),
            message: error.text(),
        }
    }

    fn internal(&self, message: Text) -> StepFailure {
        StepFailure {
            name: self.model.name.clone(),
            code: None,
            message: text!("cycle-internal", detail = message),
        }
    }

    /// The result file of each model it reads, from `context`, and the rows of each raw table,
    /// which say in `failed` why they cannot be read.
    fn inputs<'c>(
        &'c self,
        context: &'c StepContext<'_>,
        failed: &'c Failed,
    ) -> Result<BTreeMap<String, Box<dyn Input + 'c>>, StepFailure> {
        let mut inputs: BTreeMap<String, Box<dyn Input + 'c>> = BTreeMap::new();
        for (name, planned) in &self.schemas {
            if let Some(work) = self.raw.get(name) {
                let rows = RawRows::new(name, work, context, failed)?;
                inputs.insert(name.clone(), Box::new(rows));
                continue;
            }
            let path = context
                .inputs
                .get(name)
                .ok_or_else(|| self.internal(text!("cycle-no-result", name)))?;
            let input =
                ResultFile::new(self.files, path).map_err(|error| self.failure(&error.into()))?;
            let input = input.planned_as(planned);
            inputs.insert(name.clone(), Box::new(input));
        }
        Ok(inputs)
    }
}

impl ModelWork for PolarsWork<'_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let failed = Failed::default();
        let inputs = self.inputs(context, &failed)?;
        let mut output = StoredResult {
            files: self.files,
            path: context.output,
            writer: None,
        };
        execute_model(
            self.python,
            self.files,
            &self.model,
            &inputs,
            &mut output,
            context.scratch,
            context.cancel,
        )
        .map_err(|error| failed.take().unwrap_or_else(|| self.failure(&error)))?;
        output.finish().map_err(|error| self.failure(&error.into()))
    }
}

/// The place of `operation` on the Arrow IPC file `path`.
fn at(operation: Operation, path: &Path) -> Place {
    Place::new(PortName::FileSystem, operation, path.display().to_string())
}

/// The result file of a model, an input of another one.
struct ResultFile<'a> {
    files: &'a dyn FileSystem,
    path: PathBuf,
    schema: SchemaRef,
}

impl<'a> ResultFile<'a> {
    fn new(files: &'a dyn FileSystem, path: &Path) -> Result<Self, PortError> {
        let reader = FileReader::try_new(files.open(path)?, None)
            .map_err(|error| at(Operation::Read, path).decoding(&error))?;
        Ok(Self {
            files,
            path: path.to_path_buf(),
            schema: reader.schema(),
        })
    }

    /// The file with the time zones of `planned`, the schema its reader was planned against: a
    /// result a table stored, which keeps the instants, comes back in UTC (MG-REQ-0180).
    fn planned_as(self, planned: &Schema) -> Self {
        let fields = self.schema.fields().iter().map(|field| {
            let zone = planned.field_with_name(field.name()).map(Field::data_type);
            match (field.data_type(), zone) {
                (
                    DataType::Timestamp(unit, Some(_)),
                    Ok(zoned @ DataType::Timestamp(other, Some(_))),
                ) if unit == other => {
                    Arc::new(field.as_ref().clone().with_data_type(zoned.clone()))
                }
                _ => field.clone(),
            }
        });
        let fields: Fields = fields.collect();
        let schema = Schema::new_with_metadata(fields, self.schema.metadata().clone());
        Self {
            schema: Arc::new(schema),
            ..self
        }
    }
}

/// `batch` with the columns `columns` of `schema`, the same values but for the zone an instant
/// is shown in.
fn in_zones(
    batch: &RecordBatch,
    schema: &Schema,
    columns: &[usize],
) -> Result<RecordBatch, ArrowError> {
    let schema = Arc::new(schema.project(columns)?);
    let zoned = |(column, field): (&ArrayRef, &Arc<Field>)| {
        let data = column.to_data().into_builder();
        Ok(make_array(
            data.data_type(field.data_type().clone()).build()?,
        ))
    };
    let columns = batch.columns().iter().zip(schema.fields()).map(zoned);
    let columns = columns.collect::<Result<Vec<_>, ArrowError>>()?;
    RecordBatch::try_new(schema, columns)
}

impl Input for ResultFile<'_> {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }

    fn read(&self, columns: &[usize]) -> Result<Rows<'_>, PortError> {
        let stream = self.files.open(&self.path)?;
        let reader = FileReader::try_new(stream, Some(columns.to_vec()))
            .map_err(|error| at(Operation::Read, &self.path).decoding(&error))?;
        let columns = columns.to_vec();
        Ok(Box::new(reader.map(move |batch| {
            batch
                .and_then(|batch| in_zones(&batch, &self.schema, &columns))
                .map_err(|error| at(Operation::Read, &self.path).decoding(&error))
        })))
    }
}

/// The result of the model, written as the Arrow IPC file `path` under its stored names
/// (MG-REQ-0639).
struct StoredResult<'a> {
    files: &'a dyn FileSystem,
    path: &'a Path,
    writer: Option<FileWriter<Box<dyn Write + Send>>>,
}

impl StoredResult<'_> {
    /// Ends the file.
    fn finish(self) -> Result<(), PortError> {
        let place = || at(Operation::Write, self.path);
        let mut writer = self
            .writer
            .ok_or_else(|| place().failed(message!("cycle-not-written")))?;
        writer.finish().map_err(|error| place().encoding(&error))?;
        let mut stream = writer
            .into_inner()
            .map_err(|error| place().encoding(&error))?;
        stream.flush().map_err(|error| place().io(&error))
    }
}

impl Output for StoredResult<'_> {
    fn start(&mut self, schema: &SchemaRef) -> Result<(), PortError> {
        let stream = self.files.create(self.path)?;
        let writer = FileWriter::try_new(stream, &stored_schema(schema))
            .map_err(|error| at(Operation::Write, self.path).encoding(&error))?;
        self.writer = Some(writer);
        Ok(())
    }

    fn write(&mut self, batch: &RecordBatch) -> Result<(), PortError> {
        let path = self.path;
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| at(Operation::Write, path).failed(message!("cycle-rows-first")))?;
        let schema = writer.schema().clone();
        RecordBatch::try_new(schema, batch.columns().to_vec())
            .and_then(|batch| writer.write(&batch))
            .map_err(|error| at(Operation::Write, path).encoding(&error))
    }
}

/// `schema`, the result of a model, with each column under its stored name: a later column
/// whose name equals an earlier one, letter case aside, is `<name>_<n>`, so that DuckDB tells
/// them apart (MG-REQ-0639). The steps of the model read only by its Polars steps keep their
/// names: Polars tells them apart.
#[must_use]
pub fn stored_schema(schema: &Schema) -> SchemaRef {
    let names: Vec<&str> = schema
        .fields()
        .iter()
        .map(|field| field.name().as_str())
        .collect();
    let fields: Vec<Field> = schema
        .fields()
        .iter()
        .zip(stored_names(&names))
        .map(|(field, name)| field.as_ref().clone().with_name(name))
        .collect();
    Arc::new(Schema::new_with_metadata(fields, schema.metadata().clone()))
}

#[cfg(test)]
mod tests;
