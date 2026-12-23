//! Some rows of a table: what the narrower forms of `read_at` and `write` take
//! (MG-REQ-0285.2), and the default body of each over the six operations.

use std::collections::HashSet;
use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BooleanArray, RecordBatch, RecordBatchReader, new_null_array,
};
use arrow::compute::{cast, filter_record_batch};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::error::ArrowError;
use arrow::row::{OwnedRow, RowConverter, SortField};

use crate::AdapterError;
use crate::adapter::BatchStream;

/// Which rows of a version [`read_rows_at`](crate::StorageAdapter::read_rows_at) reads.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum RowFilter {
    /// The rows of one load: those whose text column `column` is `load_id`.
    Load {
        /// The column that holds the id of the load of each row.
        column: String,
        /// The load.
        load_id: String,
    },
    /// The rows of the loads after one: those whose text column `column` is greater than
    /// `load_id`, byte by byte.
    LoadsAfter {
        /// The column that holds the id of the load of each row.
        column: String,
        /// The load they come after.
        load_id: String,
    },
    /// The rows whose key is one of these: the columns of the batch are the key columns, and
    /// each of its rows is a key. NULL equals NULL.
    Keys(RecordBatch),
}

impl RowFilter {
    /// The rows of `stream` that the filter selects, batch by batch, as they pass: what
    /// [`read_rows_at`](crate::StorageAdapter::read_rows_at) does by default.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Arrow`] when the keys cannot be compared; the stream fails when
    /// it lacks a column of the filter.
    ///
    /// ```
    /// use std::sync::Arc;
    ///
    /// use arrow::array::{ArrayRef, RecordBatch, RecordBatchIterator, StringArray};
    /// use mergus_adapter::RowFilter;
    ///
    /// let loads: ArrayRef = Arc::new(StringArray::from(vec!["l1", "l2", "l3"]));
    /// let batch = RecordBatch::try_from_iter([("load", loads)])?;
    /// let schema = batch.schema();
    /// let stream = Box::new(RecordBatchIterator::new([Ok(batch)], schema));
    ///
    /// let after = RowFilter::LoadsAfter {
    ///     column: "load".to_owned(),
    ///     load_id: "l1".to_owned(),
    /// };
    /// let kept = after.select(stream)?.collect::<Result<Vec<_>, _>>()?;
    /// assert_eq!(kept.iter().map(RecordBatch::num_rows).sum::<usize>(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn select(&self, stream: BatchStream) -> Result<BatchStream, AdapterError> {
        let keep = match self {
            Self::Load { column, load_id } => Keep::Load(column.clone(), load_id.clone(), false),
            Self::LoadsAfter { column, load_id } => {
                Keep::Load(column.clone(), load_id.clone(), true)
            }
            Self::Keys(keys) => {
                let mut set = KeySet::new(&keys.schema())?;
                set.add(keys)?;
                Keep::Keys(set, true)
            }
        };
        Ok(Box::new(Kept { rows: stream, keep }))
    }
}

/// The rows a table holds once the rows of `table` whose key, its columns `key`, is one of
/// `replaced` are replaced by `data`: those it keeps, then `data`, with the columns of both.
pub(crate) fn replacing(
    table: BatchStream,
    key: &[String],
    replaced: BatchStream,
    data: BatchStream,
) -> Result<BatchStream, ArrowError> {
    let fields = key
        .iter()
        .map(|column| replaced.schema().field_with_name(column).cloned())
        .collect::<Result<Vec<Field>, _>>()?;
    let mut set = KeySet::new(&Schema::new(fields))?;
    for batch in replaced {
        set.add(&batch?)?;
    }
    let schema = both(&table.schema(), &data.schema());
    Ok(Box::new(Chained {
        kept: Kept {
            rows: table,
            keep: Keep::Keys(set, false),
        },
        data,
        schema,
    }))
}

/// The columns of `held`, then those of `written` it lacks; a column that one of them lacks
/// is nullable.
fn both(held: &Schema, written: &Schema) -> SchemaRef {
    let added = written
        .fields()
        .iter()
        .filter(|field| held.field_with_name(field.name()).is_err());
    let fields = held
        .fields()
        .iter()
        .chain(added)
        .map(|field| {
            let nullable = |schema: &Schema| {
                schema
                    .field_with_name(field.name())
                    .map_or(true, Field::is_nullable)
            };
            field
                .as_ref()
                .clone()
                .with_nullable(nullable(held) || nullable(written))
        })
        .collect::<Vec<_>>();
    Arc::new(Schema::new(fields))
}

/// `batch` with the columns of `schema`, NULL in those it lacks.
fn filled(batch: &RecordBatch, schema: &SchemaRef) -> Result<RecordBatch, ArrowError> {
    let columns = schema
        .fields()
        .iter()
        .map(|field| match batch.column_by_name(field.name()) {
            Some(column) => cast(column, field.data_type()),
            None => Ok(new_null_array(field.data_type(), batch.num_rows())),
        })
        .collect::<Result<Vec<_>, _>>()?;
    RecordBatch::try_new(Arc::clone(schema), columns)
}

/// Keys, by the comparable form of their columns.
struct KeySet {
    fields: Vec<Field>,
    converter: RowConverter,
    keys: HashSet<OwnedRow>,
}

impl KeySet {
    /// No key, of the columns of `schema`.
    fn new(schema: &Schema) -> Result<Self, ArrowError> {
        let fields: Vec<Field> = schema
            .fields()
            .iter()
            .map(|field| field.as_ref().clone())
            .collect();
        let sort = fields
            .iter()
            .map(|field| SortField::new(field.data_type().clone()))
            .collect();
        Ok(Self {
            fields,
            converter: RowConverter::new(sort)?,
            keys: HashSet::new(),
        })
    }

    /// The key of each row of `batch`, its columns found by name.
    fn of(&self, batch: &RecordBatch) -> Result<Vec<OwnedRow>, ArrowError> {
        let columns = self
            .fields
            .iter()
            .map(|field| cast(column(batch, field.name())?, field.data_type()))
            .collect::<Result<Vec<_>, _>>()?;
        let rows = self.converter.convert_columns(&columns)?;
        Ok(rows.iter().map(|row| row.owned()).collect())
    }

    /// Adds the key of each row of `batch`.
    fn add(&mut self, batch: &RecordBatch) -> Result<(), ArrowError> {
        let keys = self.of(batch)?;
        self.keys.extend(keys);
        Ok(())
    }
}

/// The column `name` of `batch`.
fn column<'b>(batch: &'b RecordBatch, name: &str) -> Result<&'b ArrayRef, ArrowError> {
    batch
        .column_by_name(name)
        .ok_or_else(|| ArrowError::SchemaError(format!("the rows have no column `{name}`")))
}

/// Which rows of a batch stay.
enum Keep {
    /// Those whose text column is the value, or, when set, greater than it.
    Load(String, String, bool),
    /// Those whose key is in the set, or, when not set, is not.
    Keys(KeySet, bool),
}

impl Keep {
    fn mask(&self, batch: &RecordBatch) -> Result<BooleanArray, ArrowError> {
        match self {
            Self::Load(name, load_id, after) => {
                let ids = cast(column(batch, name)?, &DataType::Utf8)?;
                let ids = ids.as_string::<i32>();
                Ok((0..ids.len())
                    .map(|row| {
                        let id = (!ids.is_null(row)).then(|| ids.value(row));
                        Some(id.is_some_and(|id| {
                            if *after {
                                id > load_id.as_str()
                            } else {
                                id == load_id
                            }
                        }))
                    })
                    .collect())
            }
            Self::Keys(set, inside) => Ok(set
                .of(batch)?
                .iter()
                .map(|key| Some(set.keys.contains(key) == *inside))
                .collect()),
        }
    }
}

/// The rows of a stream that `keep` keeps.
struct Kept {
    rows: BatchStream,
    keep: Keep,
}

impl Iterator for Kept {
    type Item = Result<RecordBatch, ArrowError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let kept = self.rows.next()?.and_then(|batch| {
                let mask = self.keep.mask(&batch)?;
                filter_record_batch(&batch, &mask)
            });
            // A batch with no row of the filter is no batch of the result.
            if kept.as_ref().is_ok_and(|batch| batch.num_rows() == 0) {
                continue;
            }
            return Some(kept);
        }
    }
}

impl RecordBatchReader for Kept {
    fn schema(&self) -> SchemaRef {
        self.rows.schema()
    }
}

/// The rows a table keeps, then the rows written to it.
struct Chained {
    kept: Kept,
    data: BatchStream,
    schema: SchemaRef,
}

impl Iterator for Chained {
    type Item = Result<RecordBatch, ArrowError>;

    fn next(&mut self) -> Option<Self::Item> {
        let batch = self.kept.next().or_else(|| self.data.next())?;
        Some(batch.and_then(|batch| filled(&batch, &self.schema)))
    }
}

impl RecordBatchReader for Chained {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }
}
