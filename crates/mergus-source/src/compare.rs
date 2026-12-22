//! The `compare` of a table: keys of raw missing from the source are deletes
//! (MG-REQ-0415.3), and keys of the source missing from raw older than the start of the reads
//! are very late rows (MG-REQ-0420).
//!
//! The keys of both sides are written, as they are read, to tables of the in-memory database
//! the source is attached to, which DuckDB spills to work under its memory limit; it finds
//! both kinds of keys there, and no key set is held in Mergus's memory (MG-REQ-0460.3).

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, BooleanArray, Int64Array, RecordBatch};
use arrow::compute::{cast, filter_record_batch};
use arrow::datatypes::{DataType, Int64Type};
use mergus_ports::{PortError, ResultColumn, SqlValue, Timestamp};

use crate::compare_keys::{
    BATCH, DELETED, GONE, Keys, LOADED, POSITION, RAW, SOURCE, counted, failed, list,
};
use crate::incremental::IncrementalReader;
use crate::incremental_error::{ExtractError, LateRows};
use crate::options::DeletePolicy;
use crate::read::quote_identifier;
use crate::temporal::Temporal;

/// A `compare` whose sides are being written: the keys of the source are, those of raw are
/// given to [`current`](Self::current) and [`loaded`](Self::loaded).
pub struct Comparison {
    keys: Keys,
    /// The incremental column with the start of the window and the start of the reads.
    incremental: Option<(String, Option<String>, Option<String>)>,
    source_name: String,
    table: String,
}

/// What a `compare` found, in the tables it wrote.
pub struct Found {
    keys: Keys,
    /// The number of keys the source no longer holds.
    pub deleted: i64,
    /// How many of them are of rows the load itself read.
    pub deleted_loaded: i64,
    /// The rows of the source missing from raw and older than the start of the reads
    /// (MG-REQ-0420); `None` when there is none.
    pub late: Option<LateRows>,
}

impl IncrementalReader<'_> {
    /// Returns whether a `compare` of the table is due at `now`, its last compare having run
    /// at `last`: the table declares `deletes = "compare"` and a `key`, and its
    /// `delete_check` has come (MG-REQ-0415.3).
    #[must_use]
    pub fn compare_due(&self, last: Option<Timestamp>, now: Timestamp) -> bool {
        self.options.deletes == DeletePolicy::Compare
            && !self.table.key.is_empty()
            && self.options.delete_check.is_due(last, now)
    }

    /// Starts a compare at `now`: reads the key columns of the source, and its incremental
    /// column when the table has one, into a table of the database the source is attached to.
    /// With `delete_window`, both sides keep only the rows whose incremental value is not
    /// older than `now − delete_window` (MG-REQ-0415.3). `raw` holds the columns of the raw
    /// table with their DuckDB types.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when a statement fails or `raw` lacks a column.
    pub fn comparison(
        &mut self,
        raw: &[ResultColumn],
        now: Timestamp,
    ) -> Result<Comparison, ExtractError> {
        let window = self.window(now);
        let since = self.since().map(str::to_owned);
        let mut keys = Keys {
            connection: self.attached.connection.connect_again()?,
            key: self.table.key.clone(),
        };
        keys.drop_tables()?;
        let mut columns = self.table.key.clone();
        columns.extend(
            self.table
                .incremental
                .iter()
                .filter(|column| !self.table.key.contains(column))
                .cloned(),
        );
        let typed = columns
            .iter()
            .map(|name| {
                let found = raw.iter().find(|column| &column.name == name).cloned();
                found.ok_or_else(|| {
                    PortError::Failed(format!("the raw table has no column `{name}`"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let flags = [LOADED, GONE].map(|name| ResultColumn {
            name: name.to_owned(),
            data_type: "BOOLEAN".to_owned(),
        });
        let staged = [typed.as_slice(), &flags].concat();
        keys.connection.create_empty_table(None, RAW, &staged)?;
        self.write_source_keys(&mut keys, &columns, window.as_ref())?;
        let incremental = self.table.incremental.clone();
        Ok(Comparison {
            keys,
            incremental: incremental.map(|column| (column, window, since)),
            source_name: self.source_name.clone(),
            table: self.table.name.clone(),
        })
    }

    /// The start of `delete_window` back from `now`, for a temporal incremental column.
    fn window(&self, now: Timestamp) -> Option<String> {
        let column = self.table.incremental.as_ref()?;
        let known = self.columns.iter().find(|known| &known.name == column)?;
        let temporal = Temporal::of(&known.data_type)?;
        let micros = i64::try_from(now.unix_nanos().div_euclid(1_000)).unwrap_or(i64::MAX);
        temporal.minus(
            &Temporal::Timestamp.format(micros),
            self.options.delete_window?,
        )
    }

    /// Writes `columns` of the source rows not older than `window` to [`SOURCE`].
    fn write_source_keys(
        &self,
        keys: &mut Keys,
        columns: &[String],
        window: Option<&String>,
    ) -> Result<(), PortError> {
        let selected = list("", columns);
        let alias = quote_identifier(&self.attached.alias);
        let table = quote_identifier(&self.table.name);
        // sql: identifiers quoted by quote_identifier
        let mut sql = format!("CREATE TABLE {SOURCE} AS SELECT {selected} FROM {alias}.{table}");
        let mut params = Vec::new();
        if let (Some(column), Some(since)) = (&self.table.incremental, window) {
            sql.push_str(" WHERE ");
            sql.push_str(&quote_identifier(column));
            sql.push_str(" >= ?");
            params.push(SqlValue::Text(since.clone()));
        }
        keys.connection.execute(&sql, &params).map(|_| ())
    }
}

impl Comparison {
    /// Adds the keys of `batch`, rows of the current table before the load.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when the rows lack a column or cannot be written.
    pub fn current(&mut self, batch: &RecordBatch) -> Result<(), ExtractError> {
        let none = BooleanArray::from(vec![false; batch.num_rows()]);
        self.stage(batch, none.clone(), none)
    }

    /// Adds the keys of `batch`, rows of the load, of which `deleted` marks its deletes.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when the rows lack a column or cannot be written.
    pub fn loaded(
        &mut self,
        batch: &RecordBatch,
        deleted: BooleanArray,
    ) -> Result<(), ExtractError> {
        let all = BooleanArray::from(vec![true; batch.num_rows()]);
        self.stage(batch, all, deleted)
    }

    /// Writes the keys of `batch` to [`RAW`].
    fn stage(
        &mut self,
        batch: &RecordBatch,
        loaded: BooleanArray,
        gone: BooleanArray,
    ) -> Result<(), ExtractError> {
        if batch.num_rows() == 0 {
            return Ok(());
        }
        let incremental = self.incremental.as_ref().map(|(column, ..)| column);
        let mut names: Vec<&String> = self.keys.key.iter().collect();
        names.extend(incremental.filter(|column| !self.keys.key.contains(column)));
        let flags: Vec<(&str, ArrayRef)> = vec![(LOADED, Arc::new(loaded)), (GONE, Arc::new(gone))];
        let rows = Keys::with(&names, batch, flags)?;
        Ok(self.keys.connection.append_arrow(RAW, &rows)?)
    }

    /// Finds the deleted keys and the very late rows.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when a statement fails.
    pub fn find(mut self) -> Result<Found, ExtractError> {
        let (columns, same) = (list("m.", &self.keys.key), self.keys.same("s", "m"));
        let merged = self.keys.merged();
        let mut sql = format!(
            // sql: identifiers quoted by quote_identifier
            "CREATE TABLE {DELETED} AS SELECT {columns}, m.{LOADED} FROM ({merged}) AS m \
             WHERE NOT EXISTS (SELECT 1 FROM {SOURCE} AS s WHERE {same})"
        );
        let mut params = Vec::new();
        if let Some((column, Some(window), _)) = &self.incremental {
            sql.push_str(" AND m.");
            sql.push_str(&quote_identifier(column));
            sql.push_str(" >= ?");
            params.push(SqlValue::Text(window.clone()));
        }
        self.keys.connection.execute(&sql, &params)?;
        let key = list("", &self.keys.key);
        let batch = format!(
            // sql: identifiers quoted by quote_identifier
            "CREATE TABLE {BATCH} AS SELECT {key}, CAST(0 AS BIGINT) AS {POSITION} \
             FROM {RAW} LIMIT 0"
        );
        self.keys.connection.execute(&batch, &[])?;
        let (loaded, deleted) = (quote_identifier(LOADED), quote_identifier(DELETED));
        // sql: identifiers quoted by quote_identifier
        let counts = format!("SELECT count(*), count(*) FILTER ({loaded}) FROM {deleted}");
        let counts = self.keys.one_row(&counts, &[])?;
        let late = self.late(&merged, &same)?;
        Ok(Found {
            deleted: counted(&counts, 0)?,
            deleted_loaded: counted(&counts, 1)?,
            late,
            keys: self.keys,
        })
    }

    /// The source rows missing from raw, `merged`, whose incremental value is older than the
    /// start of the reads (MG-REQ-0420.1).
    fn late(&mut self, merged: &str, same: &str) -> Result<Option<LateRows>, PortError> {
        let Some((column, _, Some(since))) = &self.incremental else {
            return Ok(None);
        };
        let column = quote_identifier(column);
        let sql = format!(
            // sql: identifiers quoted by quote_identifier
            "SELECT count(*), CAST(min(s.{column}) AS VARCHAR) FROM {SOURCE} AS s \
             WHERE s.{column} < ? AND NOT EXISTS (SELECT 1 FROM ({merged}) AS m WHERE {same})"
        );
        let found = self.keys.one_row(&sql, &[SqlValue::Text(since.clone())])?;
        let count = counted(&found, 0)?;
        if count == 0 {
            return Ok(None);
        }
        let oldest = cast(found.column(1), &DataType::Utf8).map_err(|error| failed(&error))?;
        Ok(Some(LateRows {
            source_name: self.source_name.clone(),
            table: self.table.clone(),
            count: u64::try_from(count).unwrap_or_default(),
            since: since.clone(),
            oldest: oldest.as_string::<i32>().value(0).to_owned(),
        }))
    }
}

impl Found {
    /// The key columns of the deleted keys from `first`, at most `rows` of them: those of
    /// current rows, or with `loaded` those of rows the load itself read. A page can hold
    /// fewer keys than `rows`; the last is the one that reaches [`deleted`](Self::deleted).
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when the statement fails.
    pub fn page(
        &mut self,
        first: i64,
        rows: i64,
        loaded: Option<bool>,
    ) -> Result<Vec<RecordBatch>, ExtractError> {
        let key = list("", &self.keys.key);
        // sql: identifiers quoted by quote_identifier
        let mut sql = format!("SELECT {key} FROM {DELETED} WHERE rowid >= ? AND rowid < ?");
        match loaded {
            Some(true) => sql.push_str(&[" AND ", LOADED].concat()),
            Some(false) => sql.push_str(&[" AND NOT ", LOADED].concat()),
            None => {}
        }
        let params = [
            SqlValue::Integer(first),
            SqlValue::Integer(first.saturating_add(rows)),
        ];
        Ok(self.keys.connection.query_arrow(&sql, &params)?)
    }

    /// `batch`, rows of the load, without those whose key is deleted.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when a statement fails.
    pub fn without_deleted(&mut self, batch: &RecordBatch) -> Result<RecordBatch, ExtractError> {
        let count = i64::try_from(batch.num_rows()).unwrap_or(i64::MAX);
        if self.deleted_loaded == 0 || count == 0 {
            return Ok(batch.clone());
        }
        let positions: ArrayRef = Arc::new(Int64Array::from_iter_values(0..count));
        let names: Vec<&String> = self.keys.key.iter().collect();
        let rows = Keys::with(&names, batch, vec![(POSITION, positions)])?;
        let table = quote_identifier(BATCH);
        // sql: identifiers quoted by quote_identifier
        let empty = format!("DELETE FROM {table}");
        self.keys.connection.execute(&empty, &[])?;
        self.keys.connection.append_arrow(BATCH, &rows)?;
        let same = self.keys.same("d", "b");
        let sql = format!(
            // sql: identifiers quoted by quote_identifier
            "SELECT b.{POSITION} FROM {BATCH} AS b \
             WHERE EXISTS (SELECT 1 FROM {DELETED} AS d WHERE {same})"
        );
        let mut keep = vec![true; batch.num_rows()];
        for found in self.keys.connection.query_arrow(&sql, &[])? {
            for position in found.column(0).as_primitive::<Int64Type>().values() {
                if let Some(keep) = usize::try_from(*position)
                    .ok()
                    .and_then(|position| keep.get_mut(position))
                {
                    *keep = false;
                }
            }
        }
        let kept = filter_record_batch(batch, &BooleanArray::from(keep));
        Ok(kept.map_err(|error| failed(&error))?)
    }

    /// The same result, read through a connection of its own.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when no connection opens.
    pub fn again(&mut self) -> Result<Self, ExtractError> {
        Ok(Self {
            keys: Keys {
                connection: self.keys.connection.connect_again()?,
                key: self.keys.key.clone(),
            },
            deleted: self.deleted,
            deleted_loaded: self.deleted_loaded,
            late: self.late.clone(),
        })
    }

    /// Drops the tables of the compare.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when a statement fails.
    pub fn close(mut self) -> Result<(), ExtractError> {
        Ok(self.keys.drop_tables()?)
    }
}

impl std::fmt::Debug for Comparison {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Comparison")
            .field("table", &self.table)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Found {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Found")
            .field("deleted", &self.deleted)
            .field("late", &self.late)
            .finish_non_exhaustive()
    }
}
