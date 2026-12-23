//! The checks of the forms of `read_at` and `write` on some rows: each gives the rows of the
//! whole operation (MG-REQ-0285.2).

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, RecordBatchIterator, StringArray};
use arrow::datatypes::DataType;
use mergus_adapter::{RowFilter, VersionRef, WriteMode};

use crate::calls::{self, Client};
use crate::operations::{BASE, based, unknown};
use crate::rows::{self, TABLE};
use crate::{Harness, Status};

/// The column of the loads of the kit's rows.
const LOAD: &str = "load_id";

/// The loads the kit writes, oldest first, with the ids of each.
const LOADS: [(&str, &[i64]); 3] = [("a", &[1, 2]), ("b", &[3, 4]), ("c", &[5])];

/// Fails unless `filter` gives, at `version`, the `expected` ids, which are those the filter
/// selects from the whole read.
fn expect_selected(
    client: &Client,
    version: &VersionRef,
    filter: &RowFilter,
    expected: &[i64],
) -> Result<(), String> {
    let failed = |what: &str, error: &dyn std::fmt::Display| format!("{what} failed: {error}");
    let whole = client
        .read_at(TABLE, version)
        .and_then(|stream| filter.select(stream))
        .map_err(|error| failed("read_at", &error))?;
    let whole = rows::ids(whole)?;
    let some = client
        .read_rows_at(TABLE, version, filter)
        .map_err(|error| failed("read_rows_at", &error))?;
    let some = rows::ids(some)?;
    if some == expected && whole == expected {
        return Ok(());
    }
    Err(format!(
        "read_rows_at of {filter:?} gave {some:?} and the whole read holds {whole:?} of them, \
         expected {expected:?}"
    ))
}

/// `read_at` of the rows of one load, and of the loads after one.
pub(crate) fn read_load<H: Harness>(harness: &H) -> Result<Status, String> {
    let store = calls::store(harness)?;
    let mut client = calls::open(harness, &store)?;
    let declared = client.capabilities();
    if !declared.exact_types.contains(&DataType::Utf8)
        || !declared.write_modes.contains(&WriteMode::Append)
    {
        let needs = "the adapter declares no exact text or no write mode `append`";
        return Ok(Status::NotApplicable(needs.to_owned()));
    }
    let mut version = None;
    for (load, ids) in LOADS {
        client
            .write(TABLE, WriteMode::Append, loaded(load, ids)?)
            .map_err(|error| format!("write failed: {error}"))?;
        version = Some(calls::commit(&mut client)?);
    }
    let version = version.ok_or("nothing was committed")?;
    let load = |load_id: &str| RowFilter::Load {
        column: LOAD.to_owned(),
        load_id: load_id.to_owned(),
    };
    let after = |load_id: &str| RowFilter::LoadsAfter {
        column: LOAD.to_owned(),
        load_id: load_id.to_owned(),
    };
    expect_selected(&client, &version, &load("b"), &[3, 4])?;
    expect_selected(&client, &version, &load("d"), &[])?;
    expect_selected(&client, &version, &after("a"), &[3, 4, 5])?;
    expect_selected(&client, &version, &after(""), &[1, 2, 3, 4, 5])?;
    expect_selected(&client, &version, &after("c"), &[])?;
    Ok(Status::Passed)
}

/// `ids` as the rows of the load `load`.
fn loaded(load: &str, ids: &[i64]) -> Result<mergus_adapter::BatchStream, String> {
    let loads: ArrayRef = Arc::new(StringArray::from(vec![load; ids.len()]));
    let ids: ArrayRef = Arc::new(Int64Array::from(ids.to_vec()));
    let batch =
        RecordBatch::try_from_iter_with_nullable([(rows::COLUMN, ids, true), (LOAD, loads, true)])
            .map_err(|error| format!("the kit cannot build its rows: {error}"))?;
    let schema = batch.schema();
    Ok(Box::new(RecordBatchIterator::new([Ok(batch)], schema)))
}

/// `ids` as the keys of the kit's table.
fn keys(ids: &[Option<i64>]) -> Result<RecordBatch, String> {
    let ids: ArrayRef = Arc::new(Int64Array::from(ids.to_vec()));
    RecordBatch::try_from_iter_with_nullable([(rows::COLUMN, ids, true)])
        .map_err(|error| format!("the kit cannot build its keys: {error}"))
}

/// `read_at` of the rows of given keys, and of an unknown version.
pub(crate) fn read_keys<H: Harness>(harness: &H) -> Result<Status, String> {
    let (client, _, base) = based(harness)?;
    let some = RowFilter::Keys(keys(&[Some(2), Some(9), Some(2), None])?);
    expect_selected(&client, &base, &some, &[2])?;
    let none = RowFilter::Keys(keys(&[])?);
    expect_selected(&client, &base, &none, &[])?;
    match client.read_rows_at(TABLE, &unknown(), &some) {
        Err(mergus_adapter::AdapterError::VersionUnavailable { .. }) => Ok(Status::Passed),
        Err(error) => Err(format!(
            "read_rows_at of an unknown version failed without naming it unavailable: {error}"
        )),
        Ok(_) => Err("read_rows_at of an unknown version succeeded".to_owned()),
    }
}

/// `write` that replaces the rows of given keys: those leave, the new ones enter, the others
/// stay, and nothing is visible before the commit.
pub(crate) fn write_keys<H: Harness>(harness: &H) -> Result<Status, String> {
    let (mut client, _, base) = based(harness)?;
    if !client
        .capabilities()
        .write_modes
        .contains(&WriteMode::Replace)
    {
        let needs = "write mode `replace` is not declared";
        return Ok(Status::NotApplicable(needs.to_owned()));
    }
    client
        .write_rows(
            TABLE,
            Some(&base),
            &[rows::COLUMN.to_owned()],
            rows::stream(&[2, 7])?,
            rows::stream(&[7, 8])?,
        )
        .map_err(|error| format!("write_rows failed: {error}"))?;
    calls::expect_rows(&client, &base, &BASE, "after write_rows, before its commit")?;
    let version = calls::commit(&mut client)?;
    calls::expect_rows(&client, &version, &[1, 7, 8], "after write_rows")?;
    Ok(Status::Passed)
}
