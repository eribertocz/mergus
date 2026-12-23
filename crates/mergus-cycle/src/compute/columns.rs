//! The types of the columns of a model's result (MG-REQ-0604): the ones a run holds them in, and
//! their Arrow schema, which the DuckDB engine needs declared before a segment runs.

use std::fmt::Display;
use std::sync::Arc;

use arrow::datatypes::{Field, Schema, SchemaRef};
use mergus_contracts::{Diagnostic, Location};
use mergus_engine_duckdb::column_type;
use mergus_ports::ResultColumn;
use mergus_ports::types::{change, held};
use mergus_project::ReadModel;

use super::Found;
use crate::{CycleError, Stop};

/// The code of a column Polars gives that a segment cannot hold exactly (MG-REQ-0604).
const UNREPRESENTABLE: &str = "MG-0101";

/// The code of a column of a type the result of a model cannot have (MG-REQ-0604.3).
const UNCARRIED: &str = "MG-0657";

/// The Arrow schema of `columns`, every column nullable.
///
/// # Errors
///
/// Fails with the first column whose type a run cannot carry, as `(name, type)`: [`carried`]
/// refused it before.
fn schema(columns: &[ResultColumn]) -> Result<SchemaRef, (String, String)> {
    let mut fields = Vec::with_capacity(columns.len());
    for column in columns {
        let (_, data_type) = held(&column.data_type)
            .ok_or_else(|| (column.name.clone(), column.data_type.clone()))?;
        fields.push(Field::new(&column.name, data_type, true));
    }
    Ok(Arc::new(Schema::new(fields)))
}

/// The schema of the columns `found` of the model `name`.
///
/// # Errors
///
/// Fails with [`CycleError::Internal`] when a column has a type no run carries: [`carried`]
/// refused it before.
pub(super) fn declared(name: &str, found: &[ResultColumn]) -> Result<SchemaRef, CycleError> {
    schema(found).map_err(|(column, data_type)| {
        CycleError::Internal(format!(
            "column `{column}` of `{name}` has type `{data_type}`, which no check refused"
        ))
    })
}

/// The schema of the model `name`, a `.py` step planned or a `.sql` step described.
///
/// # Errors
///
/// Fails as [`declared`] does.
pub(super) fn input_schema(
    name: &str,
    (columns, schemas): Found<'_>,
) -> Result<SchemaRef, CycleError> {
    if let Some(found) = schemas.get(name) {
        return Ok(found.clone());
    }
    let found = columns.get(name).map(Vec::as_slice).unwrap_or_default();
    declared(name, found)
}

/// The columns of `schema`, the stored result of the Polars model `name`, as DuckDB holds them.
///
/// # Errors
///
/// Stops with the diagnostic of the first column DuckDB has no type for.
pub(super) fn columns_of(name: &str, schema: &Schema) -> Result<Vec<ResultColumn>, Stop> {
    let columns = schema.fields().iter().map(|field| {
        let data_type = field.data_type();
        let held = column_type(data_type)
            .map_err(|_| unrepresentable(&format!("model `{name}`"), field.name(), data_type))?;
        Ok(ResultColumn {
            name: field.name().clone(),
            data_type: held.into(),
        })
    });
    columns.collect()
}

/// The schema of the columns `found` of `name`, a raw table or a seed.
///
/// # Errors
///
/// Stops with the diagnostic of the first column no segment carries.
pub(super) fn raw_schema(name: &str, found: &[ResultColumn]) -> Result<SchemaRef, Stop> {
    schema(found)
        .map_err(|(column, data_type)| unrepresentable(&format!("`{name}`"), &column, &data_type))
}

/// The diagnostic of the column `column` of `owner`, of a type a segment cannot hold exactly.
fn unrepresentable(owner: &str, column: &str, data_type: &dyn Display) -> Stop {
    let message =
        format!("{owner}: column `{column}` has type `{data_type}`, which a run cannot carry");
    Diagnostic::of_code(UNREPRESENTABLE, message).into()
}

/// `columns`, the result of `model`, in the types a run holds them in (MG-REQ-0604.1,
/// MG-REQ-0604.2).
///
/// # Errors
///
/// Fails with one diagnostic per column of another type, with the change that solves it
/// (MG-REQ-0604.3).
pub(crate) fn carried(
    model: &ReadModel,
    columns: Vec<ResultColumn>,
) -> Result<Vec<ResultColumn>, Vec<Diagnostic>> {
    let mut kept = Vec::with_capacity(columns.len());
    let mut refused = Vec::new();
    for column in columns {
        match held(&column.data_type) {
            Some((data_type, _)) => kept.push(ResultColumn {
                data_type: data_type.to_owned(),
                name: column.name,
            }),
            None => refused.push(uncarried(model, &column)),
        }
    }
    if refused.is_empty() {
        Ok(kept)
    } else {
        Err(refused)
    }
}

/// The diagnostic of `column` of the result of `model`, of a type no run carries.
fn uncarried(model: &ReadModel, column: &ResultColumn) -> Diagnostic {
    let (name, data_type) = (&column.name, &column.data_type);
    let message = format!(
        "`{}`: column `{name}` of model `{}` has type `{data_type}`, which the result of a model \
         cannot have; select {}",
        model.options.path,
        model.options.name,
        change(name, data_type)
    );
    Diagnostic {
        location: Some(Location {
            file: model.options.path.clone(),
            line: None,
            column: None,
        }),
        ..Diagnostic::of_code(UNCARRIED, message)
    }
}

#[cfg(test)]
mod tests {
    use arrow::datatypes::DataType;
    use mergus_ports::ResultColumn;

    use super::schema;

    fn column(name: &str, data_type: &str) -> ResultColumn {
        ResultColumn {
            name: name.to_owned(),
            data_type: data_type.to_owned(),
        }
    }

    #[test]
    fn duckdb_types_become_arrow_types() {
        let found = schema(&[column("n", "BIGINT"), column("price", "DECIMAL(18,3)")]).unwrap();
        assert_eq!(found.field(0).data_type(), &DataType::Int64);
        assert_eq!(found.field(1).data_type(), &DataType::Decimal128(18, 3));
        // MG-REQ-0604.2: held as a decimal.
        let held = schema(&[column("big", "HUGEINT")]).unwrap();
        assert_eq!(held.field(0).data_type(), &DataType::Decimal128(38, 0));
        let refused = schema(&[column("tags", "VARCHAR[]")]).unwrap_err();
        assert_eq!(refused, ("tags".to_owned(), "VARCHAR[]".to_owned()));
    }
}
