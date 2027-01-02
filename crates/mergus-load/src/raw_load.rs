//! One load of a declared table, with its mark in the same commit (MG-REQ-0542).

use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_ports::{Clock, Timestamp};

use mergus_security::Witness;

use crate::raw_write::write_raw;
use crate::registry::{LoadMode, LoadRecord, LoadResult, micros, record_load, write_record};
use crate::{RawError, RawLoad};

/// The watermarks of a load: the incremental column's value it started from and the one it
/// reached, in text. Both are `None` for a table without `incremental`. With them, when the
/// last `compare` of the table ran.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watermarks {
    /// `watermark_before`: `None` for a first load.
    pub before: Option<String>,
    /// `watermark_after`.
    pub after: Option<String>,
    /// `deletes_checked_at`: the load's `_extracted_at` when it ran a `compare`, else `None`
    /// (MG-REQ-0415.3).
    pub deletes_checked_at: Option<Timestamp>,
}

/// Writes `load` into raw through `store` and its row of `mergus.loads`, in
/// one commit (MG-REQ-0542.1). A load that fails writes nothing else than its row: `failed`,
/// with 0 rows, `watermark_after` equal to `watermark_before` and its code. Its `mode` is
/// `incremental` for a table with `incremental` and a watermark to start from, and `full`
/// otherwise. `witness` checks the row for a secret value it saw (MG-REQ-0145).
///
/// Returns the version of the commit.
///
/// # Errors
///
/// - the [`RawError`] of the write, once the failed load is recorded;
/// - [`RawError::Registry`] when its row cannot be written, and [`RawError::Storage`] when the
///   commit fails; nothing of the load is then in the store.
pub fn load_raw(
    (store, witness): (&mut dyn StorageAdapter, Option<&Witness>),
    clock: &dyn Clock,
    load: &RawLoad,
    previous: Option<&VersionRef>,
    watermarks: &Watermarks,
) -> Result<VersionRef, RawError> {
    let mode = if load.table.incremental.is_some() && watermarks.before.is_some() {
        LoadMode::Incremental
    } else {
        LoadMode::Full
    };
    let done = write_raw(store, load, previous).and_then(|()| {
        let row = record(clock, load, mode, watermarks, Outcome::Ok);
        write_record(store, witness, (&row, None)).map_err(RawError::Registry)?;
        Ok(store.commit()?)
    });
    if let Err(error) = &done {
        // The failure of the load is the error reported; what it had written is forgotten, or
        // nothing more is committed.
        if store.discard().is_ok() {
            let row = record(clock, load, mode, watermarks, Outcome::Failed(error.code()));
            record_load(store, witness, &row).ok();
        }
    }
    done
}

/// How a load ended, for its row of `mergus.loads`.
#[derive(Clone, Copy)]
pub(crate) enum Outcome<'a> {
    /// It was written.
    Ok,
    /// It failed, with the `MG-####` code of its error.
    Failed(Option<&'a str>),
}

/// The row of `mergus.loads` of `load`, read in `mode`, ending now by `clock`. A failed load has
/// 0 rows and keeps its `watermark_before` (MG-REQ-0514.1).
pub(crate) fn record(
    clock: &dyn Clock,
    load: &RawLoad,
    mode: LoadMode,
    watermarks: &Watermarks,
    outcome: Outcome<'_>,
) -> LoadRecord {
    let rows: usize = load.rows.iter().map(|batch| batch.num_rows()).sum();
    let elapsed = micros(clock.now()).saturating_sub(micros(load.extracted_at));
    let (rows, after, result, error_code) = match outcome {
        Outcome::Ok => (
            i64::try_from(rows).unwrap_or(i64::MAX),
            watermarks.after.clone(),
            LoadResult::Ok,
            None,
        ),
        Outcome::Failed(code) => (
            0,
            watermarks.before.clone(),
            LoadResult::Failed,
            code.map(str::to_owned),
        ),
    };
    LoadRecord {
        load_id: load.load_id.clone(),
        source: load.source.clone(),
        table: load.table.name.clone(),
        mode,
        rows,
        watermark_before: watermarks.before.clone(),
        watermark_after: after,
        started_at: load.extracted_at,
        duration_ms: elapsed.max(0) / 1_000,
        result,
        error_code,
        deletes_checked_at: watermarks.deletes_checked_at,
    }
}
