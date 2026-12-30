//! The marks of the loads, `mergus.loads`, `mergus.load_files` and `mergus.raw_columns`, read once
//! for all the tables a run or a check works on (MG-REQ-1355.2).

use std::collections::BTreeSet;

use mergus_adapter::{AdapterError, BatchStream, HeldRows, StorageAdapter, VersionRef};
use mergus_ops::RawTable;

use crate::file_registry::LOAD_FILES;
use crate::raw_reads::of_table;
use crate::registry::LOADS;
use crate::registry_read::{TableLoads, loads_in, unreadable};
use crate::{RAW_COLUMNS, RawError};

/// The rows of every registry about the tables `wanted`, none read yet. Each registry names a
/// table by its columns `connection` and `table`.
pub(crate) fn registries(wanted: BTreeSet<RawTable>) -> HeldRows {
    let wanted = wanted
        .into_iter()
        .map(|(source, table)| vec![source, table])
        .collect();
    HeldRows::new(
        [LOADS, LOAD_FILES, RAW_COLUMNS],
        ["connection", "table"],
        wanted,
    )
}

/// What was read of the registries.
pub(crate) struct Registries(HeldRows);

impl Registries {
    /// Nothing read yet, for questions about the tables `wanted`: those of the check.
    pub(crate) fn of(wanted: BTreeSet<RawTable>) -> Self {
        Self(registries(wanted))
    }

    /// The rows of the registry `name` about `table`, in `store` at `version`; `None` when the
    /// registry does not exist yet.
    fn rows(
        &self,
        (store, version): (&dyn StorageAdapter, &VersionRef),
        name: &str,
        (source, table): (&str, &str),
    ) -> Result<Option<BatchStream>, RawError> {
        let of_table = of_table(source, table).map_err(unreadable)?;
        match self.0.read(store, (name, version), &of_table) {
            Ok(rows) => Ok(Some(rows)),
            Err(AdapterError::VersionUnavailable { .. }) => Ok(None),
            Err(error) => Err(RawError::Registry(error)),
        }
    }

    /// The loads of `table`, a source and its table, recorded in `mergus.loads` of `store`; none
    /// when no load was ever recorded.
    pub(crate) fn loads(
        &self,
        store: (&dyn StorageAdapter, &VersionRef),
        table: (&str, &str),
    ) -> Result<TableLoads, RawError> {
        self.rows(store, LOADS, table)?
            .map_or_else(|| Ok(TableLoads::default()), loads_in)
    }

    /// The rows of `mergus.load_files` of `store` about `table`, `None` when it does not exist yet.
    pub(crate) fn files(
        &self,
        store: (&dyn StorageAdapter, &VersionRef),
        table: (&str, &str),
    ) -> Result<Option<BatchStream>, RawError> {
        self.rows(store, LOAD_FILES, table)
    }
}
