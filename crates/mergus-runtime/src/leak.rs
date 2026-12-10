//! INV-06 asserted at runtime (MG-REQ-0145) on what the run writes itself: the rows of the
//! ops tables, the catalog documents and the manifest are checked for a secret value the
//! process read before they are written. A violation is an internal error, `MG-1304`: the
//! run stops and nothing is published (`architecture/invariants.md`).

use std::error::Error;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::datatypes::DataType;
use mergus_adapter::AdapterError;
use mergus_security::{SecretLeak, Witness};

/// Whether `error`, or an error it was caused by, is a [`SecretLeak`].
pub(crate) fn is_leak(error: &AdapterError) -> bool {
    let mut cause: Option<&(dyn Error + 'static)> = match error {
        AdapterError::Storage(source) => Some(source.as_ref()),
        _ => None,
    };
    while let Some(error) = cause {
        if error.is::<SecretLeak>() {
            return true;
        }
        cause = error.source();
    }
    false
}

/// Checks every text value of `batch`, about to be written to the ops table `table`, for a
/// secret value `witness` saw; `None` checks nothing.
///
/// # Errors
///
/// Fails with [`AdapterError::Storage`] caused by a [`SecretLeak`], before anything of the
/// batch is written.
pub(crate) fn check_ops_rows(
    witness: Option<&Witness>,
    table: &str,
    batch: &RecordBatch,
) -> Result<(), AdapterError> {
    let Some(witness) = witness else {
        return Ok(());
    };
    let output = format!("ops table `{table}`");
    for column in batch.columns() {
        let values: Vec<&[u8]> = match column.data_type() {
            DataType::Utf8 => texts(column.as_string::<i32>().iter()),
            DataType::LargeUtf8 => texts(column.as_string::<i64>().iter()),
            DataType::Utf8View => texts(column.as_string_view().iter()),
            DataType::Binary => column.as_binary::<i32>().iter().flatten().collect(),
            DataType::LargeBinary => column.as_binary::<i64>().iter().flatten().collect(),
            _ => continue,
        };
        for value in values {
            witness
                .check(&output, value)
                .map_err(|leak| AdapterError::Storage(Box::new(leak)))?;
        }
    }
    Ok(())
}

/// The bytes of the non-null `values`.
fn texts<'v>(values: impl Iterator<Item = Option<&'v str>>) -> Vec<&'v [u8]> {
    values.flatten().map(str::as_bytes).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{Int64Array, RecordBatch, StringArray};
    use arrow::datatypes::{DataType, Field, Schema};
    use mergus_ports::Environment;
    use mergus_security::{SecretRef, Witness};
    use mergus_sim::SimEnvironment;

    use super::{check_ops_rows, is_leak};
    use crate::RawError;

    fn rows(message: &str) -> RecordBatch {
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("message", DataType::Utf8, true),
        ]));
        RecordBatch::try_new(
            schema,
            vec![
                Arc::new(Int64Array::from(vec![1])),
                Arc::new(StringArray::from(vec![Some(message)])),
            ],
        )
        .unwrap()
    }

    #[test]
    fn mg_req_0145_ops_row_with_secret_is_not_written() {
        let witness = Witness::new();
        let variable = SecretRef::from_name("token").unwrap().variable();
        let environment = SimEnvironment::new([(variable.as_str(), "s3cr3t")], None);
        let _ = witness.environment(&environment).var(&variable);
        check_ops_rows(Some(&witness), "loads", &rows("ok")).unwrap();
        check_ops_rows(None, "loads", &rows("failed: s3cr3t refused")).unwrap();
        let error =
            check_ops_rows(Some(&witness), "loads", &rows("failed: s3cr3t refused")).unwrap_err();
        assert!(is_leak(&error));
        assert!(!error.to_string().contains("s3cr3t"), "{error}");
        let raw = RawError::Registry(error);
        assert_eq!(raw.code(), Some("MG-1304"));
        assert!(raw.to_string().contains("INV-06"), "{raw}");
    }
}
