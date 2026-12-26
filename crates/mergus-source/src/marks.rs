//! The rows an incremental read keeps up to a key, counted by the source (MG-REQ-0514).

use arrow::array::AsArray;
use arrow::compute::cast;
use arrow::datatypes::{DataType, Int64Type};
use arrow::record_batch::RecordBatch;
use mergus_ports::{PortError, SqlText, quote_identifier, quote_qualified, sql};

use crate::incremental::IncrementalReader;
use crate::incremental_error::ExtractError;
use crate::read::last_key;

impl IncrementalReader<'_> {
    /// The rows the read keeps from its start through the key of the last row of `through`,
    /// or all of them without one: what a resumed load read before it was interrupted, or
    /// the whole read of a load whose last commit was made (MG-REQ-0514). Counted by the
    /// source with `SELECT count(*)`, the incremental filter and `<key> <= ?` bound.
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when the statement fails or `through` lacks a key
    /// column.
    pub fn rows_through(&mut self, through: Option<&RecordBatch>) -> Result<i64, ExtractError> {
        let from = quote_qualified(&[&self.attached.alias, &self.table.name]);
        let mut conditions = Vec::new();
        let mut params = Vec::new();
        if let (Some(column), Some(since)) = (&self.table.incremental, &self.read.since) {
            conditions.push(sql!("{column} >= ?", column = quote_identifier(column)));
            params.push(since.clone());
        }
        if let Some(through) = through.filter(|_| !self.table.key.is_empty()) {
            let key = self.table.key.iter().map(|c| quote_identifier(c));
            let marks = SqlText::placeholders(self.table.key.len());
            let columns = SqlText::join(key, &sql!(", "));
            conditions.push(match self.table.key.as_slice() {
                [_] => sql!("{columns} <= ?", columns),
                _ => sql!("({columns}) <= ({marks})", columns, marks),
            });
            params.extend(last_key(std::slice::from_ref(through), &self.table.key)?);
        }
        let mut sql = sql!("SELECT count(*) FROM {from}", from);
        if !conditions.is_empty() {
            sql.push(&sql!(" WHERE "));
            sql.push(&SqlText::join(conditions, &sql!(" AND ")));
        }
        let rows = self.attached.connection.query_arrow(&sql, &params)?;
        let count = rows
            .iter()
            .find(|batch| batch.num_rows() > 0)
            .and_then(|batch| batch.columns().first())
            .and_then(|column| cast(column, &DataType::Int64).ok())
            .map(|column| column.as_primitive::<Int64Type>().value(0));
        Ok(count.ok_or_else(|| PortError::Failed("the source returned no count".to_owned()))?)
    }
}
