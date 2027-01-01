//! The store of the project, open to rename a loaded table in it.

use arrow::array::AsArray as _;
use arrow::datatypes::Int64Type;
use mergus_adapter_ducklake::signature;
use mergus_load::RAW;
use mergus_ports::{
    DatabaseConnection, PortError, SqlText, SqlValue, Writer, quote_qualified, sql,
};
use mergus_project::comparable;

use super::{BETWEEN, RenamingError, raw};

/// The store of the project, open.
pub(super) struct Store {
    pub(super) session: Box<dyn DatabaseConnection>,
    pub(super) alias: String,
    pub(super) writer: Option<Writer>,
}

impl Store {
    /// The loaded table `name`, quoted.
    pub(super) fn table(&self, name: &str) -> SqlText {
        quote_qualified(&[&self.alias, RAW, name])
    }

    /// Says in the version of the open transaction who asked for the rename (MG-REQ-0552.1).
    pub(super) fn sign(&mut self, from: &str, to: &str) -> Result<(), PortError> {
        let Some(writer) = &self.writer else {
            return Ok(());
        };
        let (sign, values) = signature(&self.alias, writer, &format!("rename of {from} to {to}"));
        self.session.execute(&sign, &values).map(|_| ())
    }

    pub(super) fn run(&mut self, statement: &SqlText) -> Result<(), PortError> {
        self.session.execute(statement, &[]).map(|_| ())
    }

    /// The number that `query` gives.
    pub(super) fn number(
        &mut self,
        query: &SqlText,
        values: &[SqlValue],
    ) -> Result<i64, PortError> {
        let batches = self.session.query_arrow(query, values)?;
        let mut numbers = batches
            .iter()
            .filter_map(|batch| batch.column(0).as_primitive_opt::<Int64Type>())
            .flat_map(|column| column.iter().flatten());
        Ok(numbers.next().unwrap_or_default())
    }

    /// Whether it has the loaded table `name`, written so.
    pub(super) fn has(&mut self, name: &str) -> Result<bool, PortError> {
        let query = sql!(
            "SELECT count(*) FROM duckdb_tables() \
             WHERE database_name = ? AND schema_name = ? AND table_name = ?"
        );
        let values = [self.alias.as_str(), RAW, name].map(|it| SqlValue::Text(it.to_owned()));
        Ok(self.number(&query, &values)? > 0)
    }

    /// Puts the rows of `old` in the new table `new`, in the open transaction; `false` when `old`
    /// is not there.
    pub(super) fn renamed(&mut self, old: &str, new: &str) -> Result<bool, RenamingError> {
        if !self.has(old)? {
            return Ok(false);
        }
        if comparable(old) == comparable(new) {
            let between = format!("{old}{BETWEEN}");
            self.copied(old, &between)?;
            self.copied(&between, new)?;
        } else {
            self.copied(old, new)?;
        }
        Ok(true)
    }

    /// Copies `old` to `new`, checks that both have the same rows and drops `old`.
    pub(super) fn copied(&mut self, old: &str, new: &str) -> Result<(), RenamingError> {
        let (from, to) = (self.table(old), self.table(new));
        self.run(&sql!("CREATE TABLE {to} AS SELECT * FROM {from}", to, from))?;
        let differs = sql!(
            "SELECT count(*) FROM ((SELECT * FROM {from} EXCEPT ALL SELECT * FROM {to}) \
             UNION ALL (SELECT * FROM {to} EXCEPT ALL SELECT * FROM {from}))",
            from,
            to
        );
        if self.number(&differs, &[])? != 0 {
            return Err(RenamingError::Differs { name: raw(new) });
        }
        Ok(self.run(&sql!("DROP TABLE {from}", from))?)
    }
}
