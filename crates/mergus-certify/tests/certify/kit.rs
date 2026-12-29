// size: one adapter in memory with a flaw for each check, and the test of each check
//! MG-REQ-0289: the kit passes a conforming in-memory adapter, and fails adapters that break
//! one rule each: the check named in the report is the one that breaks.

use std::sync::{Arc, Mutex};

use arrow::array::{
    Array, ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator, StringArray,
};
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, RowFilter, StorageAdapter,
    VersionRef, Versioning, WriteMode,
};
use mergus_certify::{Faults, Harness, Status, certify};

/// The one rule a flawed adapter breaks.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
enum Flaw {
    None,
    /// `write` changes the newest version in place.
    VisibleWrite,
    /// `commit` publishes a new version, then its rows one by one.
    PartialCommit,
    /// `expire` deletes every version but the newest.
    ExpireLive,
    /// `read_at` collects the version before it returns.
    CollectedRead,
    /// `read_rows_at` gives every row.
    UnfilteredRows,
    /// `write_rows` replaces the whole table.
    ReplacedAll,
    /// None, but its harness does not count the rows a read gives.
    Uncounted,
    /// None, but it stores no text exactly.
    NoText,
}

/// One row: its `id` and its `load_id`.
#[cfg(test)]
type Row = (i64, Option<String>);

/// One version: its rows, `None` once expired. Versions take no time: every one is inside
/// any rollback window longer than zero.
#[cfg(test)]
type Version = Option<Vec<Row>>;

/// The versions of one store, shared by its clients.
#[cfg(test)]
type Lake = Arc<Mutex<Vec<Version>>>;

#[cfg(test)]
struct Memory {
    lake: Lake,
    faults: Arc<Faults>,
    flaw: Flaw,
    staged: Vec<(WriteMode, Vec<Row>)>,
}

#[cfg(test)]
impl Memory {
    /// One storage call: fails once the kit crashed the client.
    fn call(&self) -> Result<(), AdapterError> {
        if self.faults.crashed() {
            return Err(AdapterError::Storage("simulated crash".into()));
        }
        Ok(())
    }

    fn index(version: &VersionRef) -> Option<usize> {
        version.as_str().parse().ok()
    }
}

#[cfg(test)]
fn apply(mode: WriteMode, before: &mut Vec<Row>, rows: &[Row]) {
    if mode == WriteMode::Replace {
        before.clear();
    }
    before.extend_from_slice(rows);
}

#[cfg(test)]
fn rows(data: BatchStream) -> Result<Vec<Row>, AdapterError> {
    let mut rows = Vec::new();
    for batch in data {
        let batch = batch?;
        let loads = batch
            .column_by_name("load_id")
            .map(|loads| loads.as_string::<i32>().clone());
        let ids = batch.column_by_name("id").unwrap();
        let ids = ids.as_primitive::<Int64Type>().values().iter();
        rows.extend(ids.enumerate().map(|(row, id)| {
            let load = loads.as_ref().filter(|loads| loads.is_valid(row));
            (*id, load.map(|loads| loads.value(row).to_owned()))
        }));
    }
    Ok(rows)
}

#[cfg(test)]
impl StorageAdapter for Memory {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            versioning: Versioning::Native,
            multi_table_transactions: false,
            concurrent_clients: true,
            exact_types: match self.flaw {
                Flaw::NoText => vec![DataType::Int64],
                _ => vec![DataType::Int64, DataType::Utf8],
            },
            write_modes: vec![WriteMode::Append, WriteMode::Replace],
        }
    }

    fn write(&mut self, _: &str, mode: WriteMode, data: BatchStream) -> Result<(), AdapterError> {
        self.call()?;
        let rows = rows(data)?;
        if self.flaw == Flaw::VisibleWrite {
            let mut lake = self.lake.lock().unwrap();
            if let Some(Some(newest)) = lake.last_mut() {
                apply(mode, newest, &rows);
            }
        }
        self.staged.push((mode, rows));
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let staged = std::mem::take(&mut self.staged);
        if self.flaw == Flaw::PartialCommit {
            // A new version first, then its rows one storage call at a time.
            self.call()?;
            let mut lake = self.lake.lock().unwrap();
            let newest = lake.iter().rev().find_map(Clone::clone);
            lake.push(newest.or_else(|| Some(Vec::new())));
            let index = lake.len() - 1;
            drop(lake);
            for (mode, rows) in staged {
                if mode == WriteMode::Replace {
                    self.lake.lock().unwrap()[index] = Some(Vec::new());
                }
                for row in rows {
                    self.call()?;
                    if let Some(rows) = &mut self.lake.lock().unwrap()[index] {
                        rows.push(row);
                    }
                }
            }
            return Ok(VersionRef::new(index.to_string()));
        }
        self.call()?;
        let mut lake = self.lake.lock().unwrap();
        let mut rows = lake.iter().rev().find_map(Clone::clone).unwrap_or_default();
        for (mode, written) in staged {
            apply(mode, &mut rows, &written);
        }
        // The storage may give rows outside a read too, which the kit does not count.
        self.faults.given(rows.len() as u64);
        lake.push(Some(rows));
        Ok(VersionRef::new((lake.len() - 1).to_string()))
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.staged.clear();
        Ok(())
    }

    fn pin_recipe(&self, _: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.call()?;
        let known =
            Self::index(version).is_some_and(|index| index < self.lake.lock().unwrap().len());
        if known {
            Ok(PinRecipe::new(format!(
                "memory version {}",
                version.as_str()
            )))
        } else {
            Err(AdapterError::Storage("unknown version".into()))
        }
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.call()?;
        let lake = self.lake.lock().unwrap();
        let rows = Self::index(version)
            .and_then(|index| lake.get(index))
            .and_then(Clone::clone)
            .ok_or_else(|| AdapterError::VersionUnavailable {
                table: table.to_owned(),
                version: version.clone(),
            })?;
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, true),
            Field::new("load_id", DataType::Utf8, true),
        ]));
        let faults = Arc::clone(&self.faults);
        let counted = self.flaw != Flaw::Uncounted;
        let of = Arc::clone(&schema);
        // The storage gives 1 000 rows at a time.
        let batches = (0..rows.len()).step_by(1_000).map(move |start| {
            let end = rows.len().min(start + 1_000);
            if counted {
                faults.given((end - start) as u64);
            }
            let rows = &rows[start..end];
            let ids: ArrayRef = Arc::new(Int64Array::from_iter_values(rows.iter().map(|r| r.0)));
            let loads: StringArray = rows.iter().map(|row| row.1.clone()).collect();
            RecordBatch::try_new(Arc::clone(&of), vec![ids, Arc::new(loads)])
        });
        if self.flaw == Flaw::CollectedRead {
            let batches: Vec<_> = batches.collect();
            return Ok(Box::new(RecordBatchIterator::new(batches, schema)));
        }
        Ok(Box::new(RecordBatchIterator::new(batches, schema)))
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.call()?;
        let mut lake = self.lake.lock().unwrap();
        let newest = lake.len().saturating_sub(1);
        for (index, rows) in lake.iter_mut().enumerate() {
            let live = retention.live.contains(&VersionRef::new(index.to_string()));
            let in_window = !retention.rollback_window.is_zero();
            let kept = if self.flaw == Flaw::ExpireLive {
                index == newest
            } else {
                live || in_window
            };
            if !kept {
                *rows = None;
            }
        }
        Ok(())
    }
}

/// A [`Memory`] whose forms on some rows give every row or replace the whole table.
#[cfg(test)]
struct OtherRows(Memory);

#[cfg(test)]
impl StorageAdapter for OtherRows {
    fn capabilities(&self) -> Capabilities {
        self.0.capabilities()
    }

    fn write(&mut self, to: &str, mode: WriteMode, data: BatchStream) -> Result<(), AdapterError> {
        self.0.write(to, mode, data)
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.0.commit()
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.0.discard()
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.0.pin_recipe(table, version)
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.0.read_at(table, version)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.0.expire(retention)
    }

    fn read_rows_at(
        &self,
        table: &str,
        version: &VersionRef,
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        let stream = self.0.read_at(table, version)?;
        if self.0.flaw == Flaw::UnfilteredRows {
            return Ok(stream);
        }
        rows.select(stream)
    }

    fn write_rows(
        &mut self,
        table: &str,
        version: Option<&VersionRef>,
        key: &[String],
        replaced: BatchStream,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        if self.0.flaw == Flaw::ReplacedAll {
            return self.0.write(table, WriteMode::Replace, data);
        }
        self.0.write_rows(table, version, key, replaced, data)
    }
}

#[cfg(test)]
struct MemoryHarness(Flaw);

#[cfg(test)]
impl Harness for MemoryHarness {
    type Store = Lake;

    fn store(&self) -> Result<Lake, AdapterError> {
        Ok(Arc::default())
    }

    fn open(
        &self,
        lake: &Lake,
        faults: Arc<Faults>,
    ) -> Result<Box<dyn StorageAdapter>, AdapterError> {
        let memory = Memory {
            lake: Arc::clone(lake),
            faults,
            flaw: self.0,
            staged: Vec::new(),
        };
        Ok(match self.0 {
            Flaw::UnfilteredRows | Flaw::ReplacedAll => Box::new(OtherRows(memory)),
            // The contract's own forms, as in an adapter written before them.
            _ => Box::new(memory),
        })
    }
}

/// Returns the names of the checks the adapter with `flaw` fails.
#[cfg(test)]
fn failed(flaw: Flaw) -> Vec<&'static str> {
    certify(&MemoryHarness(flaw))
        .failures()
        .map(|outcome| outcome.check)
        .collect()
}

#[test]
fn mg_req_0289_kit_passes_a_conforming_adapter() {
    let undeclared = ["write replace period", "write merge by key"];
    assert_eq!(not_applicable(Flaw::None), undeclared);
    let text = not_applicable(Flaw::NoText);
    assert!(text.contains(&"read_at of a load"), "{text:?}");
}

/// The checks that do not apply to the adapter with `flaw`, which passes every other one.
#[cfg(test)]
fn not_applicable(flaw: Flaw) -> Vec<&'static str> {
    let report = certify(&MemoryHarness(flaw));
    assert!(report.passed(), "{report}");
    let outcomes = report.outcomes().iter();
    outcomes
        .filter(|outcome| matches!(outcome.status, Status::NotApplicable(_)))
        .map(|outcome| outcome.check)
        .collect()
}

#[test]
fn mg_req_0289_kit_fails_a_write_visible_before_commit() {
    let failed = failed(Flaw::VisibleWrite);
    assert!(
        failed.contains(&"write invisible before commit"),
        "{failed:?}"
    );
}

#[test]
fn mg_req_0289_kit_fails_a_partial_commit_at_a_crash() {
    // Concurrent clients may also see the half-filled version, so other checks can fail too.
    let failed = failed(Flaw::PartialCommit);
    assert!(
        failed.contains(&"crash between write and commit"),
        "{failed:?}"
    );
}

#[test]
fn mg_req_0289_kit_fails_an_expire_of_live_versions() {
    let failed = failed(Flaw::ExpireLive);
    assert!(failed.contains(&"expire keeps live versions"), "{failed:?}");
    assert!(
        failed.contains(&"expire keeps the rollback window"),
        "{failed:?}"
    );
}

#[test]
fn mg_req_0279_kit_fails_a_read_that_collects_the_version() {
    let failed = failed(Flaw::CollectedRead);
    assert_eq!(failed, ["read_at streams"], "{failed:?}");
}

#[test]
fn mg_req_0279_kit_fails_a_harness_that_does_not_count_the_rows() {
    let failed = failed(Flaw::Uncounted);
    assert_eq!(failed, ["read_at streams"], "{failed:?}");
}

#[test]
fn mg_req_0285_2_kit_fails_a_form_that_gives_other_rows() {
    let failed_reads = failed(Flaw::UnfilteredRows);
    assert_eq!(failed_reads, ["read_at of a load", "read_at of keys"]);
    let failed_writes = failed(Flaw::ReplacedAll);
    assert_eq!(failed_writes, ["write of keys"]);
}
