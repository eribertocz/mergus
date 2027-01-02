//! A storage adapter in memory: each commit is a version holding every table's rows.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{AsArray, RecordBatch, RecordBatchIterator, new_null_array};
use arrow::compute::concat_batches;
use arrow::datatypes::{Schema, SchemaRef};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    Versioning, WriteMode,
};

use mergus_load::LOADS;

/// The rows of every table at one version.
type Tables = BTreeMap<String, RecordBatch>;

#[cfg(test)]
/// Keeps every committed version, and the writes staged since the last commit.
#[derive(Default)]
pub struct Memory {
    versions: Vec<Tables>,
    staged: Vec<(String, WriteMode, RecordBatch)>,
    /// The tables of every `write`, in order.
    pub writes: Vec<(String, WriteMode)>,
    /// The retention of every `expire`, in order.
    pub expired: Vec<Retention>,
    /// Whether `commit` fails, dropping what was staged.
    pub fail_commits: bool,
    /// The commits left before a crash, shared by the stores of one process; `None` never
    /// crashes. A commit with none left fails, dropping what was staged.
    pub crash: Option<Arc<std::sync::atomic::AtomicUsize>>,
}

#[cfg(test)]
impl Memory {
    /// The rows of `table` at the newest version.
    pub fn latest(&self, table: &str) -> RecordBatch {
        self.versions.last().unwrap()[table].clone()
    }

    /// The name of every table at the newest version.
    pub fn tables(&self) -> Vec<String> {
        self.versions.last().unwrap().keys().cloned().collect()
    }

    /// The rows of `table` at version `version`, counted from 1.
    pub fn at(&self, table: &str, version: usize) -> RecordBatch {
        self.versions[version - 1][table].clone()
    }

    /// The number of rows of `table` at version `version`, 0 without it.
    pub fn held(&self, table: &str, version: usize) -> usize {
        let table = self.versions[version - 1].get(table);
        table.map_or(0, RecordBatch::num_rows)
    }

    /// The number of commits.
    pub fn commits(&self) -> usize {
        self.versions.len()
    }

    /// The code of each failed load it holds, when it holds the marks of failed loads and nothing
    /// else: no row of theirs reached it.
    pub fn failed_loads(&self) -> Vec<String> {
        let tables = self.versions.last().unwrap();
        assert_eq!(tables.keys().collect::<Vec<_>>(), [LOADS]);
        let marks = &tables[LOADS];
        let text = |name: &str| {
            let column = marks.column_by_name(name).unwrap().as_string::<i32>();
            let values = column.iter().map(|value| value.unwrap().to_owned());
            values.collect::<Vec<String>>()
        };
        assert!(text("result").iter().all(|result| result == "failed"));
        text("error_code")
    }
}

#[cfg(test)]
impl StorageAdapter for Memory {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            versioning: Versioning::Native,
            multi_table_transactions: true,
            concurrent_clients: false,
            exact_types: Vec::new(),
            write_modes: vec![WriteMode::Append, WriteMode::Replace],
        }
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let schema = data.schema();
        let batches: Vec<RecordBatch> = data.collect::<Result<_, _>>().unwrap();
        let rows = concat_batches(&schema, &batches).unwrap();
        self.writes.push((table.to_owned(), mode));
        self.staged.push((table.to_owned(), mode, rows));
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        if let Some(left) = &self.crash {
            use std::sync::atomic::Ordering;
            if left.load(Ordering::SeqCst) == 0 {
                self.staged.clear();
                return Err(AdapterError::Storage("the process crashed".into()));
            }
            left.fetch_sub(1, Ordering::SeqCst);
        }
        if self.fail_commits {
            self.staged.clear();
            return Err(AdapterError::Storage("commit refused".into()));
        }
        let mut tables = self.versions.last().cloned().unwrap_or_default();
        for (table, mode, rows) in std::mem::take(&mut self.staged) {
            let rows = match (mode, tables.get(&table)) {
                (WriteMode::Append, Some(old)) => {
                    let schema = widened(&old.schema(), &rows.schema());
                    let both = [filled(old, &schema), filled(&rows, &schema)];
                    concat_batches(&schema, &both).unwrap()
                }
                (_, Some(old)) => filled(&rows, &widened(&old.schema(), &rows.schema())),
                _ => rows,
            };
            tables.insert(table, rows);
        }
        self.versions.push(tables);
        Ok(VersionRef::new(self.versions.len().to_string()))
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.staged.clear();
        Ok(())
    }

    fn pin_recipe(&self, _table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        Ok(PinRecipe::new(version.as_str().to_owned()))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        let unavailable = || AdapterError::VersionUnavailable {
            table: table.to_owned(),
            version: version.clone(),
        };
        let index: usize = version.as_str().parse().map_err(|_| unavailable())?;
        let rows = self
            .versions
            .get(index.wrapping_sub(1))
            .and_then(|tables| tables.get(table))
            .ok_or_else(unavailable)?
            .clone();
        let schema: Arc<Schema> = rows.schema();
        Ok(Box::new(RecordBatchIterator::new([Ok(rows)], schema)))
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.expired.push(retention.clone());
        Ok(())
    }
}

#[cfg(test)]
/// The columns of `held`, then those of `written` it lacks, nullable: `write` adds the
/// columns a table lacks and keeps those the stream lacks (MG-REQ-0285.1).
fn widened(held: &SchemaRef, written: &SchemaRef) -> SchemaRef {
    let mut fields: Vec<_> = held
        .fields()
        .iter()
        .map(|field| field.as_ref().clone())
        .collect();
    for field in written.fields() {
        if held.field_with_name(field.name()).is_err() {
            fields.push(field.as_ref().clone().with_nullable(true));
        }
    }
    let fields = fields
        .into_iter()
        .map(|field| {
            let both = held.field_with_name(field.name()).is_ok()
                && written.field_with_name(field.name()).is_ok();
            let nullable = field.is_nullable() || !both;
            field.with_nullable(nullable)
        })
        .collect::<Vec<_>>();
    Arc::new(Schema::new(fields))
}

#[cfg(test)]
/// `rows` with the columns of `schema`, NULL in those it lacks.
fn filled(rows: &RecordBatch, schema: &SchemaRef) -> RecordBatch {
    let columns = schema
        .fields()
        .iter()
        .map(|field| match rows.column_by_name(field.name()) {
            Some(column) => column.clone(),
            None => new_null_array(field.data_type(), rows.num_rows()),
        })
        .collect();
    RecordBatch::try_new(Arc::clone(schema), columns).unwrap()
}
