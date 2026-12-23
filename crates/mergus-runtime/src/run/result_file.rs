//! The result files of the Polars steps: the one of each model a step reads, and the one its
//! model leaves for the next ones (MG-REQ-0679).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, RecordBatch, make_array};
use arrow::datatypes::{DataType, Field, Fields, Schema, SchemaRef};
use arrow::error::ArrowError;
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_engine_polars::{Input, Output, Rows};
use mergus_plan::stored_names;
use mergus_ports::{FileSystem, Place, PortError, PortName};

/// The place of `operation` on the Arrow IPC file `path`.
fn at(operation: &'static str, path: &Path) -> Place {
    Place::new(PortName::FileSystem, operation, path.display().to_string())
}

/// The result file of a model, an input of another one.
pub(super) struct ResultFile<'a> {
    files: &'a dyn FileSystem,
    path: PathBuf,
    schema: SchemaRef,
}

impl<'a> ResultFile<'a> {
    pub(super) fn new(files: &'a dyn FileSystem, path: &Path) -> Result<Self, PortError> {
        let reader = FileReader::try_new(files.open(path)?, None)
            .map_err(|error| at("read", path).decoding(&error))?;
        Ok(Self {
            files,
            path: path.to_path_buf(),
            schema: reader.schema(),
        })
    }

    /// The file with the time zones of `planned`, the schema its reader was planned against: a
    /// result a table stored, which keeps the instants, comes back in UTC (MG-REQ-0180).
    pub(super) fn planned_as(self, planned: &Schema) -> Self {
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
            .map_err(|error| at("read", &self.path).decoding(&error))?;
        let columns = columns.to_vec();
        Ok(Box::new(reader.map(move |batch| {
            batch
                .and_then(|batch| in_zones(&batch, &self.schema, &columns))
                .map_err(|error| at("read", &self.path).decoding(&error))
        })))
    }
}

/// The result of the model, written as the Arrow IPC file `path` under its stored names
/// (MG-REQ-0639).
pub(super) struct StoredResult<'a> {
    pub(super) files: &'a dyn FileSystem,
    pub(super) path: &'a Path,
    pub(super) writer: Option<FileWriter<Box<dyn Write + Send>>>,
}

impl StoredResult<'_> {
    /// Ends the file.
    pub(super) fn finish(self) -> Result<(), PortError> {
        let place = || at("write", self.path);
        let mut writer = self
            .writer
            .ok_or_else(|| place().failed("it was not written"))?;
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
            .map_err(|error| at("write", self.path).encoding(&error))?;
        self.writer = Some(writer);
        Ok(())
    }

    fn write(&mut self, batch: &RecordBatch) -> Result<(), PortError> {
        let path = self.path;
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| at("write", path).failed("it has rows before its schema"))?;
        let schema = writer.schema().clone();
        RecordBatch::try_new(schema, batch.columns().to_vec())
            .and_then(|batch| writer.write(&batch))
            .map_err(|error| at("write", path).encoding(&error))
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
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Int64Array, RecordBatch, TimestampMicrosecondArray};
    use arrow::datatypes::{DataType, Field, Schema};
    use mergus_engine_polars::{Input, Output};
    use mergus_sim::SimFileSystem;

    use super::{ResultFile, StoredResult, stored_schema};

    /// The result of a model is a file that the next model reads.
    #[test]
    fn mg_req_0679_a_polars_result_is_the_input_of_the_next_model() {
        let files = SimFileSystem::new();
        let path = Path::new("/result.arrow");
        let result = || StoredResult {
            files: &files,
            path,
            writer: None,
        };
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
        let ids = Arc::new(Int64Array::from(vec![1, 2]));
        let batch = RecordBatch::try_new(schema.clone(), vec![ids]).unwrap();
        let mut output = result();
        output.start(&schema).unwrap();
        output.write(&batch).unwrap();
        output.finish().unwrap();
        let input = ResultFile::new(&files, path).unwrap();
        let rows: Result<Vec<_>, _> = input.read(&[0]).unwrap().collect();
        assert_eq!(rows.unwrap(), std::slice::from_ref(&batch));

        // Without its schema no rows are written, and no file ends.
        assert!(result().write(&batch).is_err());
        assert!(result().finish().is_err());
    }

    /// MG-REQ-0180: a table gives an instant back in UTC; the next model reads it in the zone
    /// the first one gave it, and every other column as it is.
    #[test]
    fn mg_req_0180_a_stored_result_is_read_in_its_zone() {
        let rows = |zone: &str| {
            let ids: ArrayRef = Arc::new(Int64Array::from(vec![1, 2]));
            let at = TimestampMicrosecondArray::from(vec![Some(1_700_000_000_000_000), None]);
            let at: ArrayRef = Arc::new(at.with_timezone(zone));
            RecordBatch::try_from_iter_with_nullable([("id", ids, true), ("at", at, true)]).unwrap()
        };
        let files = SimFileSystem::new();
        let path = Path::new("/result.arrow");
        let (stored, planned) = (rows("UTC"), rows("America/Lima"));
        let mut output = StoredResult {
            files: &files,
            path,
            writer: None,
        };
        output.start(&stored.schema()).unwrap();
        output.write(&stored).unwrap();
        output.finish().unwrap();
        let input = ResultFile::new(&files, path).unwrap();
        let input = input.planned_as(&planned.schema());
        assert_eq!(input.schema(), planned.schema());
        let read: Result<Vec<_>, _> = input.read(&[0, 1]).unwrap().collect();
        assert_eq!(read.unwrap(), [planned]);
    }

    #[test]
    fn mg_req_0639_a_polars_result_is_stored_under_numbered_names() {
        let schema = Schema::new(vec![
            Field::new("nombre", DataType::Utf8, true),
            Field::new("Nombre", DataType::Int64, false),
            Field::new("id", DataType::Int64, true),
        ]);
        let stored = stored_schema(&schema);
        let names: Vec<&str> = stored.fields().iter().map(|f| f.name().as_str()).collect();
        assert_eq!(names, ["nombre", "Nombre_1", "id"]);
        assert_eq!(stored.field(1).data_type(), &DataType::Int64);
        assert!(!stored.field(1).is_nullable());
    }
}
