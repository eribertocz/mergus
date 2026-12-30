//! The rows of some tables about some keys, read once: a caller that asks about one key after
//! another reads each table once, whatever the number of keys (MG-REQ-1355.2).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, AsArray, RecordBatch, RecordBatchIterator, StringArray};
use arrow::array::{RecordBatchReader, UInt32Array};
use arrow::compute::{cast, take_record_batch};
use arrow::datatypes::{DataType, SchemaRef};
use arrow::error::ArrowError;

use crate::{AdapterError, BatchStream, RowFilter, StorageAdapter, VersionRef};

/// A key: the text of each key column, in the order of the columns.
type Key = Vec<String>;

/// The rows of one table, by key.
struct Table {
    /// The columns the table was read with; `None` when it does not exist yet.
    schema: Option<SchemaRef>,
    /// The rows of each key, in the order they were read, then written.
    rows: BTreeMap<Key, Vec<RecordBatch>>,
}

/// The rows of some tables that hold the same text key columns, for the keys wanted. Each
/// table is read at the first question about it, with the rows of every key wanted, and
/// answers the questions about one key from there.
pub struct HeldRows {
    tables: BTreeSet<String>,
    columns: Vec<String>,
    wanted: BTreeSet<Key>,
    /// Each table read, by name.
    held: RefCell<BTreeMap<String, Table>>,
}

impl HeldRows {
    /// Nothing read yet, for questions about the keys `wanted` of `tables`, whose key columns
    /// are `columns`.
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/adapter/example.rs"));
    /// # fn main() -> Result<(), AdapterError> {
    /// let mut store = Memory::default();
    /// store.write("loads", WriteMode::Append, data(row("erp")?))?;
    /// let version = store.commit()?;
    ///
    /// let wanted = BTreeSet::from([vec!["erp".to_owned()]]);
    /// let held = HeldRows::new(["loads"], ["source"], wanted);
    /// let erp = RowFilter::Keys(row("erp")?);
    /// assert_eq!(count(held.read(&store, ("loads", &version), &erp)?)?, 1);
    /// # Ok(())
    /// # }
    /// ```
    pub fn new<'n>(
        tables: impl IntoIterator<Item = &'n str>,
        columns: impl IntoIterator<Item = &'n str>,
        wanted: BTreeSet<Vec<String>>,
    ) -> Self {
        Self {
            tables: tables.into_iter().map(str::to_owned).collect(),
            columns: columns.into_iter().map(str::to_owned).collect(),
            wanted,
            held: RefCell::default(),
        }
    }

    /// The rows `rows` of `table`, read from `adapter` at `version` at the first question about
    /// it, whatever the version of the next ones. A question that is not about one wanted key of
    /// one of the tables is asked of `adapter`.
    ///
    /// # Errors
    ///
    /// Fails as [`StorageAdapter::read_rows_at`] does.
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/adapter/example.rs"));
    /// # fn main() -> Result<(), AdapterError> {
    /// let mut store = Memory::default();
    /// store.write("loads", WriteMode::Append, data(row("erp")?))?;
    /// let version = store.commit()?;
    ///
    /// let (held, erp) = (held(), RowFilter::Keys(row("erp")?));
    /// assert_eq!(count(held.read(&store, ("loads", &version), &erp)?)?, 1);
    /// // The next question reads nothing: an adapter without the table answers it as well.
    /// assert_eq!(count(held.read(&Memory::default(), ("loads", &version), &erp)?)?, 1);
    /// # Ok(())
    /// # }
    /// ```
    pub fn read(
        &self,
        adapter: &dyn StorageAdapter,
        (table, version): (&str, &VersionRef),
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        self.read_with(adapter, (table, version), rows, &[])
    }

    /// The rows [`HeldRows::read`] gives, with those of `pending`, each with its table, which
    /// `adapter` does not hold yet.
    pub(crate) fn read_with(
        &self,
        adapter: &dyn StorageAdapter,
        (table, version): (&str, &VersionRef),
        rows: &RowFilter,
        pending: &[(String, RecordBatch)],
    ) -> Result<BatchStream, AdapterError> {
        let key = self.key(rows).filter(|key| self.wanted.contains(key));
        let (Some(key), true) = (key, self.tables.contains(table)) else {
            return adapter.read_rows_at(table, version, rows);
        };
        let mut held = self.held.borrow_mut();
        if !held.contains_key(table) {
            let mut read = self.load(adapter, (table, version))?;
            for (_, batch) in pending.iter().filter(|(name, _)| name == table) {
                read.add(&self.columns, batch)?;
            }
            held.insert(table.to_owned(), read);
        }
        let found = held.get(table).and_then(|held| {
            let schema = held.schema.clone()?;
            let batches = held.rows.get(&key).cloned().unwrap_or_default();
            Some((schema, batches))
        });
        let (schema, batches) = found.ok_or_else(|| AdapterError::VersionUnavailable {
            table: table.to_owned(),
            version: version.clone(),
        })?;
        let batches = batches.into_iter().map(Ok);
        Ok(Box::new(RecordBatchIterator::new(batches, schema)))
    }

    /// The rows of the keys wanted that `table` holds in `adapter` at `version`.
    fn load(
        &self,
        adapter: &dyn StorageAdapter,
        (table, version): (&str, &VersionRef),
    ) -> Result<Table, AdapterError> {
        let mut held = Table {
            schema: None,
            rows: BTreeMap::new(),
        };
        let stream = match adapter.read_rows_at(table, version, &self.filter()?) {
            Err(AdapterError::VersionUnavailable { .. }) => return Ok(held),
            stream => stream?,
        };
        held.schema = Some(stream.schema());
        for batch in stream {
            held.add(&self.columns, &batch?)?;
        }
        Ok(held)
    }

    /// Adds `batch`, rows written to `table` since it was read; a table not read yet takes them
    /// from those pending or committed.
    pub(crate) fn wrote(&self, table: &str, batch: &RecordBatch) -> Result<(), ArrowError> {
        match self.held.borrow_mut().get_mut(table) {
            Some(held) => held.add(&self.columns, batch),
            None => Ok(()),
        }
    }

    /// Whether `table` is one of its tables.
    pub(crate) fn holds(&self, table: &str) -> bool {
        self.tables.contains(table)
    }

    /// Forgets what was read, such as when another process wrote the tables since.
    pub(crate) fn forget(&self) {
        self.held.borrow_mut().clear();
    }

    /// The rows about any of the keys wanted.
    fn filter(&self) -> Result<RowFilter, ArrowError> {
        let columns = self.columns.iter().enumerate().map(|(at, name)| {
            let values: StringArray = self.wanted.iter().map(|key| key.get(at)).collect();
            (name, Arc::new(values) as ArrayRef)
        });
        RecordBatch::try_from_iter(columns).map(RowFilter::Keys)
    }

    /// The one key whose rows `rows` selects.
    fn key(&self, rows: &RowFilter) -> Option<Key> {
        let RowFilter::Keys(keys) = rows else {
            return None;
        };
        if keys.num_rows() != 1 || keys.num_columns() != self.columns.len() {
            return None;
        }
        let value = |name: &String| {
            let column = keys.column_by_name(name)?.as_string_opt::<i32>()?;
            column.is_valid(0).then(|| column.value(0).to_owned())
        };
        self.columns.iter().map(value).collect()
    }
}

impl Table {
    /// Adds the rows of `batch`, each to the key its `columns` hold.
    fn add(&mut self, columns: &[String], batch: &RecordBatch) -> Result<(), ArrowError> {
        self.schema.get_or_insert_with(|| batch.schema());
        let columns = columns
            .iter()
            .map(|name| text(batch, name))
            .collect::<Result<Vec<_>, _>>()?;
        let mut rows: BTreeMap<Key, Vec<u32>> = BTreeMap::new();
        for (row, at) in (0_u32..).zip(0..batch.num_rows()) {
            let value =
                |column: &StringArray| column.is_valid(at).then(|| column.value(at).to_owned());
            if let Some(key) = columns.iter().map(value).collect::<Option<Key>>() {
                rows.entry(key).or_default().push(row);
            }
        }
        // One batch holds the rows of every key, each key a slice of it.
        let order: UInt32Array = rows.values().flatten().copied().collect();
        let sorted = take_record_batch(batch, &order)?;
        let mut start = 0;
        for (key, rows) in rows {
            let own = sorted.slice(start, rows.len());
            self.rows.entry(key).or_default().push(own);
            start += rows.len();
        }
        Ok(())
    }
}

/// The column `name` of `batch` as text.
fn text(batch: &RecordBatch, name: &str) -> Result<StringArray, ArrowError> {
    let column = batch
        .column_by_name(name)
        .ok_or_else(|| ArrowError::SchemaError(format!("no column `{name}`")))?;
    Ok(cast(column, &DataType::Utf8)?.as_string::<i32>().clone())
}
