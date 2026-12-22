//! The check that `read_at` streams (MG-REQ-0279).

use crate::rows::{self, TABLE};
use crate::{Faults, Harness, Status, calls};

/// The rows of one batch the kit writes, and the size of a batch its bound counts in.
const BATCH_ROWS: u64 = 8_192;

/// The batches of the version the check reads, more than ten times one batch.
const BATCHES: u64 = 16;

/// The most batches of [`BATCH_ROWS`] rows an adapter may hold in memory during a read: the
/// one it returns next, and what it reads ahead.
const BOUND: u64 = 4;

/// Reads a version of [`BATCHES`] batches and fails when the adapter ever holds more than
/// [`BOUND`] of them, which are the rows its storage gave it and it did not return yet
/// (MG-REQ-0279.2). As the version is longer than the bound, the first batch comes before the
/// last one is read from storage (MG-REQ-0279.1).
pub(crate) fn bounded<H: Harness>(harness: &H) -> Result<Status, String> {
    let store = calls::store(harness)?;
    let faults = Faults::new();
    let mut client = calls::open_with(harness, &store, faults.clone())?;
    let mode = rows::base_mode(&client.capabilities())?;
    let total = BATCHES * BATCH_ROWS;
    let ids: Vec<i64> = (0..total.cast_signed()).collect();
    let version = calls::publish(&mut client, mode, &ids)?;
    let before = faults.rows_read();
    let stream = client
        .read_at(TABLE, &version)
        .map_err(|error| format!("read_at version `{}` failed: {error}", version.as_str()))?;
    let (mut returned, mut held) = (0, faults.rows_read() - before);
    for batch in stream {
        let batch = batch.map_err(|error| format!("read_at stream failed: {error}"))?;
        // The rows of this batch are the kit's from here on, but the adapter held them.
        held = held.max((faults.rows_read() - before).saturating_sub(returned));
        returned += batch.num_rows() as u64;
    }
    let read = faults.rows_read() - before;
    if returned != total {
        return Err(format!("read_at returned {returned} rows of {total}"));
    }
    if read < total {
        return Err(format!(
            "the harness reported {read} rows given by the storage for {total} returned"
        ));
    }
    if held > BOUND * BATCH_ROWS {
        return Err(format!(
            "read_at held {held} rows in memory, more than {BOUND} batches of {BATCH_ROWS} rows"
        ));
    }
    Ok(Status::Passed)
}
