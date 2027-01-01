//! The versions of a store: each one says who asked for it, what it did and in which run
//! (MG-REQ-0552).

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::AdapterError;
use mergus_ports::{SqlText, SqlValue, Timestamp, quote_literal, sql};
use serde_json::Value;

use crate::DuckLakeSession;
use crate::error::port;
use crate::intermediate::{text_column, timestamp};
use crate::snapshots::int_column;

/// The member of what a version keeps besides its reason that says the run that wrote it.
pub(crate) const RUN: &str = "run_id";

/// One version of a store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// Its number.
    pub number: i64,
    /// When it was committed, to the microsecond.
    pub at: Timestamp,
    /// What it did; `None` when another program wrote it.
    pub reason: Option<String>,
    /// Who asked for it; `None` when it does not say.
    pub by: Option<String>,
    /// The run that wrote it; `None` when another program did.
    pub run_id: Option<String>,
}

impl DuckLakeSession {
    /// Every version the store keeps, the newest first (MG-REQ-0552.2). The first one of all, which
    /// DuckLake makes with an empty store, is not one of them.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the catalog cannot be read.
    pub fn versions(&self) -> Result<Vec<Version>, AdapterError> {
        let query = sql!(
            "SELECT snapshot_id, epoch_us(snapshot_time) AS micros, \
             COALESCE(commit_message, '') AS reason, COALESCE(author, '') AS author, \
             COALESCE(commit_extra_info, '') AS extra \
             FROM ducklake_snapshots(?) WHERE snapshot_id > 0 ORDER BY snapshot_id DESC"
        );
        let store = [SqlValue::Text(self.alias().to_owned())];
        let batches = self
            .connection()
            .query_arrow(&query, &store)
            .map_err(port)?;
        let texts = |index| text_column(&batches, index, &query);
        let numbers = int_column(&batches, 0, &query)?.into_iter();
        let said = texts(2)?.into_iter().zip(texts(3)?).zip(texts(4)?);
        let versions = numbers.zip(int_column(&batches, 1, &query)?).zip(said);
        Ok(versions
            .map(|((number, micros), ((reason, by), extra))| {
                let run_id = run_of(&extra);
                Version {
                    number,
                    at: timestamp(micros),
                    reason: run_id.is_some().then_some(reason),
                    by: Some(by).filter(|by| !by.is_empty()),
                    run_id,
                }
            })
            .collect())
    }

    /// The numbers of the versions that changed each table, by its name with its schema: that of a
    /// table that is no longer there too.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the catalog cannot be read.
    pub fn changes(&self) -> Result<BTreeMap<String, BTreeSet<i64>>, AdapterError> {
        let query = changes(self.tables(), self.alias());
        let batches = self.connection().query_arrow(&query, &[]).map_err(port)?;
        let mut changes: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
        let numbers = int_column(&batches, 0, &query)?;
        for (number, table) in numbers.into_iter().zip(text_column(&batches, 1, &query)?) {
            changes.entry(table).or_default().insert(number);
        }
        Ok(changes)
    }
}

/// The run that a version which keeps `extra` says it is of.
fn run_of(extra: &str) -> Option<String> {
    let extra: Value = serde_json::from_str(extra).ok()?;
    Some(extra.get(RUN)?.as_str()?.to_owned())
}

/// The query of each version of the store `alias`, whose own tables are `tables`, with each table
/// that it changed: a version names one it made, and gives the number of one it wrote in.
fn changes(tables: &SqlText, alias: &str) -> SqlText {
    sql!(
        "WITH changed AS (SELECT snapshot_id, \
                                 unnest(flatten(map_values(changes))) AS what \
                          FROM ducklake_snapshots({alias})), \
              named AS (SELECT DISTINCT CAST(t.table_id AS VARCHAR) AS id, \
                               s.schema_name || '.' || t.table_name AS name \
                        FROM {tables}.ducklake_table AS t \
                        JOIN {tables}.ducklake_schema AS s ON s.schema_id = t.schema_id) \
         SELECT DISTINCT snapshot_id, name FROM changed \
         JOIN named ON what = id OR replace(what, '\"', '') = name",
        alias = quote_literal(alias),
        tables
    )
}
