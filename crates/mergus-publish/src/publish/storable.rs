//! Before step 1 of stage 6: every candidate column has a type the gold adapter stores
//! exactly (MG-REQ-0905.3).

use arrow::datatypes::DataType;
use mergus_adapter::StorageAdapter;
use mergus_adapter_ducklake::in_utc;

use super::error::PublishError;
use super::stage::GoldTable;

/// Whether every value of `data_type` is of a type in `exact`: those a list, a struct or a map
/// holds, or its own.
fn is_exact(exact: &[DataType], data_type: &DataType) -> bool {
    match data_type {
        DataType::List(item) | DataType::Map(item, _) => is_exact(exact, item.data_type()),
        DataType::Struct(fields) => {
            let mut fields = fields.iter();
            fields.all(|field| is_exact(exact, field.data_type()))
        }
        other => exact.contains(&in_utc(other)),
    }
}

/// Checks the type of each column of each candidate of `tables` against the types `gold`
/// declares it stores exactly (`Capabilities::exact_types`). Gold stores the instants of a
/// column with a time zone, and gives them back in UTC.
///
/// # Errors
///
/// Fails with [`PublishError::UnstorableType`], naming the model, the column and the type,
/// at the first column of another type.
pub(super) fn storable(
    gold: &dyn StorageAdapter,
    tables: &[GoldTable],
) -> Result<(), PublishError> {
    let exact = gold.capabilities().exact_types;
    for table in tables {
        let Some((_, data)) = &table.write else {
            continue;
        };
        let schema = data.schema();
        if let Some(field) = schema
            .fields()
            .iter()
            .find(|field| !is_exact(&exact, field.data_type()))
        {
            return Err(PublishError::UnstorableType {
                model: table.model.clone(),
                column: field.name().clone(),
                data_type: field.data_type().to_string(),
            });
        }
    }
    Ok(())
}
