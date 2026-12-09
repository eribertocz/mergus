//! INV-06 asserted at runtime (MG-REQ-0145) on what the run writes itself: the rows of the
//! ops tables, the catalog documents and the manifest are checked for a secret value the
//! process read before they are written. A violation is an internal error, `MG-1304`: the
//! run stops and nothing is published (`architecture/invariants.md`).

use std::error::Error;

use arrow::array::{Array, AsArray, RecordBatch, RecordBatchIterator};
use arrow::datatypes::DataType;
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    WriteMode,
};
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

/// A storage adapter whose writes are checked by a [`Witness`] first: a batch holding a
/// secret value in a text column fails the write with [`AdapterError::Storage`] caused by a
/// [`SecretLeak`], and nothing of it is written.
pub(crate) struct WitnessedStore<'a> {
    inner: Box<dyn StorageAdapter + 'a>,
    witness: &'a Witness,
    output: String,
}

impl<'a> WitnessedStore<'a> {
    /// `inner`, named `output` in a leak's message, checked by `witness`.
    pub(crate) fn new(
        inner: Box<dyn StorageAdapter + 'a>,
        witness: &'a Witness,
        output: &str,
    ) -> Self {
        Self {
            inner,
            witness,
            output: output.to_owned(),
        }
    }

    /// Checks every text value of `batch`.
    fn check(&self, table: &str, batch: &RecordBatch) -> Result<(), SecretLeak> {
        let output = format!("{} table `{table}`", self.output);
        for column in batch.columns() {
            let values: Vec<&[u8]> = match column.data_type() {
                DataType::Utf8 => column
                    .as_string::<i32>()
                    .iter()
                    .flatten()
                    .map(str::as_bytes)
                    .collect(),
                DataType::LargeUtf8 => column
                    .as_string::<i64>()
                    .iter()
                    .flatten()
                    .map(str::as_bytes)
                    .collect(),
                DataType::Utf8View => column
                    .as_string_view()
                    .iter()
                    .flatten()
                    .map(str::as_bytes)
                    .collect(),
                DataType::Binary => column.as_binary::<i32>().iter().flatten().collect(),
                DataType::LargeBinary => column.as_binary::<i64>().iter().flatten().collect(),
                _ => continue,
            };
            for value in values {
                self.witness.check(&output, value)?;
            }
        }
        Ok(())
    }
}

impl StorageAdapter for WitnessedStore<'_> {
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let schema = data.schema();
        let batches = data.collect::<Result<Vec<_>, _>>()?;
        for batch in &batches {
            self.check(table, batch)
                .map_err(|leak| AdapterError::Storage(Box::new(leak)))?;
        }
        let stream = RecordBatchIterator::new(batches.into_iter().map(Ok), schema);
        self.inner.write(table, mode, Box::new(stream))
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.inner.commit()
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.inner.pin_recipe(table, version)
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.inner.read_at(table, version)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.inner.expire(retention)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{Int64Array, RecordBatch, RecordBatchIterator, StringArray};
    use arrow::datatypes::{DataType, Field, Schema};
    use mergus_adapter::{AdapterError, StorageAdapter, WriteMode};
    use mergus_ports::Environment;
    use mergus_security::{SecretRef, Witness};
    use mergus_sim::SimEnvironment;

    use super::{WitnessedStore, is_leak};
    use crate::RawError;

    /// A store that keeps the tables written to it, and fails nothing.
    #[derive(Default)]
    struct Kept(Vec<String>);

    impl StorageAdapter for Kept {
        fn capabilities(&self) -> mergus_adapter::Capabilities {
            mergus_adapter::Capabilities::default()
        }
        fn write(
            &mut self,
            table: &str,
            _: WriteMode,
            _: mergus_adapter::BatchStream,
        ) -> Result<(), AdapterError> {
            self.0.push(table.to_owned());
            Ok(())
        }
        fn commit(&mut self) -> Result<mergus_adapter::VersionRef, AdapterError> {
            Err(unused())
        }
        fn pin_recipe(
            &self,
            _: &str,
            _: &mergus_adapter::VersionRef,
        ) -> Result<mergus_adapter::PinRecipe, AdapterError> {
            Err(unused())
        }
        fn read_at(
            &self,
            _: &str,
            _: &mergus_adapter::VersionRef,
        ) -> Result<mergus_adapter::BatchStream, AdapterError> {
            Err(unused())
        }
        fn expire(&mut self, _: &mergus_adapter::Retention) -> Result<(), AdapterError> {
            Err(unused())
        }
    }

    /// The error of an operation the test does not use.
    fn unused() -> AdapterError {
        AdapterError::Storage("not used by the test".into())
    }

    fn rows(message: &str) -> mergus_adapter::BatchStream {
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("message", DataType::Utf8, true),
        ]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int64Array::from(vec![1])),
                Arc::new(StringArray::from(vec![Some(message)])),
            ],
        )
        .unwrap();
        Box::new(RecordBatchIterator::new([Ok(batch)], schema))
    }

    #[test]
    fn mg_req_0145_ops_row_with_secret_is_not_written() {
        let witness = Witness::new();
        let variable = SecretRef::from_name("token").unwrap().variable();
        let environment = SimEnvironment::new([(variable.as_str(), "s3cr3t")], None);
        let _ = witness.environment(&environment).var(&variable);
        let mut store = WitnessedStore::new(Box::new(Kept::default()), &witness, "ops");
        store.write("loads", WriteMode::Append, rows("ok")).unwrap();
        let error = store
            .write("loads", WriteMode::Append, rows("failed: s3cr3t refused"))
            .unwrap_err();
        assert!(is_leak(&error));
        assert!(!error.to_string().contains("s3cr3t"), "{error}");
        let raw = RawError::Registry(error);
        assert_eq!(raw.code(), Some("MG-1304"));
        assert!(raw.to_string().contains("INV-06"), "{raw}");
    }
}
