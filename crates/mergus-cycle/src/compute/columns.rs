//! The tables of a run as Arrow holds them, and the declared columns that the code of a model
//! gives and reads (MG-REQ-0388, MG-REQ-0604).

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::datatypes::{Schema, SchemaRef};
use mergus_contracts::text;
use mergus_ports::{ResultColumn, types};
use mergus_project::{Declaration, ProjectError, ReadProject, comparable};

use super::is_raw;
use crate::{CycleError, Stop, project_diagnostic};

/// The tables that the models of a run read, as they are described before one is computed.
#[derive(Clone, Default)]
pub(crate) struct Tables {
    /// The columns of each raw table and seed, by its lowercase name, as its last load or its
    /// source has them.
    pub(crate) raw: BTreeMap<String, Vec<ResultColumn>>,
    /// The schema of the result of each model, as its file has it.
    pub(crate) models: BTreeMap<String, SchemaRef>,
}

impl Tables {
    /// The columns that the code sees of `table`: the declared ones, or, for a step of a
    /// preview, which has no declaration, those of its result.
    ///
    /// # Errors
    ///
    /// Fails with [`CycleError::Internal`] when nothing says them.
    pub(super) fn seen(&self, project: &ReadProject, table: &str) -> Result<SchemaRef, CycleError> {
        match project.declaration(table) {
            Some(declaration) => declared(declaration),
            None => self.result(table),
        }
    }

    /// The name that raw has for each declared column of `table` that Pauta writes in another way
    /// (MG-REQ-0609.7).
    pub(super) fn named(&self, project: &ReadProject, table: &str) -> BTreeMap<String, String> {
        let given = self.raw.get(&table.to_lowercase());
        let Some((declaration, given)) = project.declaration(table).zip(given) else {
            return BTreeMap::new();
        };
        let given: Vec<&str> = given.iter().map(|it| it.name.as_str()).collect();
        let connected = declaration.connected(&given).into_iter();
        let other = connected.filter(|(declared, raw)| comparable(declared) != comparable(raw));
        other
            .map(|(declared, raw)| (declared.to_owned(), raw.to_owned()))
            .collect()
    }

    /// The columns that the code sees of `table`, as DuckDB holds them.
    ///
    /// # Errors
    ///
    /// Fails as [`Tables::seen`] does.
    pub(crate) fn columns(
        &self,
        project: &ReadProject,
        table: &str,
    ) -> Result<Vec<ResultColumn>, CycleError> {
        Ok(columns_of(&*self.seen(project, table)?))
    }

    /// The schema of the result of the model `name`.
    ///
    /// # Errors
    ///
    /// Fails with [`CycleError::Internal`] when it is not described yet.
    pub(super) fn result(&self, name: &str) -> Result<SchemaRef, CycleError> {
        let found = self.models.get(name).cloned();
        found.ok_or_else(|| CycleError::Internal(text!("cycle-no-result", name)))
    }

    /// Checks each external table that the tables `read` name: that it is there (`T217`), that it
    /// has its declared columns, and that their values fit in the declared types.
    ///
    /// # Errors
    ///
    /// Stops with the diagnostic of everything that is wrong in them.
    pub(super) fn checked<'n>(
        &self,
        project: &ReadProject,
        read: impl Iterator<Item = &'n String>,
    ) -> Result<(), Stop> {
        let mut faults = Vec::new();
        for name in read.filter(|name| is_raw(name)) {
            let Some(declaration) = project.declaration(name) else {
                continue;
            };
            match self.raw.get(&name.to_lowercase()) {
                Some(given) => {
                    faults.extend(declaration.check_external(given));
                }
                None => faults.push(declaration.missing()),
            }
        }
        if faults.is_empty() {
            return Ok(());
        }
        let faults = faults.into_iter().map(ProjectError::Pauta);
        Err(Stop::Refused(
            faults.map(|fault| project_diagnostic(&fault)).collect(),
        ))
    }
}

/// The columns that `declaration` says, in its order.
///
/// # Errors
///
/// Fails with [`CycleError::Internal`] when one has a type that Arrow has not: every type of Pauta
/// has one.
pub(crate) fn declared(declaration: &Declaration) -> Result<SchemaRef, CycleError> {
    let columns = declaration.columns.iter().map(|column| {
        let data_type = column.data_type.duckdb();
        types::field(&column.name, &data_type).ok_or_else(|| {
            let (column, name) = (&column.name, &declaration.name);
            CycleError::Internal(text!("cycle-type-not-refused", column, name, data_type))
        })
    });
    let columns: Vec<_> = columns.collect::<Result<_, _>>()?;
    Ok(Arc::new(Schema::new(columns)))
}

/// The columns of `schema`, each in the type DuckDB holds it in, or in the one Arrow gives it when
/// DuckDB has none.
pub(super) fn columns_of(schema: &Schema) -> Vec<ResultColumn> {
    let columns = schema.fields().iter().map(|field| ResultColumn {
        name: field.name().clone(),
        data_type: types::duckdb_type(field)
            .map_or_else(|| field.data_type().to_string(), Into::into),
    });
    columns.collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use mergus_ports::{FileSystem as _, ResultColumn};
    use mergus_sim::{SimFileSystem, SimSqlParser};

    use super::Tables;
    use crate::{ReadPorts, read_project};

    /// A column whose name Pauta writes in another way is read by the name that raw has; one that
    /// differs only in capitals is the same for DuckDB.
    #[test]
    fn mg_req_0609_7_a_column_is_read_by_the_name_that_raw_has() {
        let (files, root) = (SimFileSystem::new(), Path::new("/project"));
        for (path, text) in [
            ("code/project.toml", "name = \"shop\"\n"),
            (
                "code/sources/erp.toml",
                "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\n\
                 [tables.orders]\nkey = \"id\"\n",
            ),
            (
                "code/sources/orders.model.yaml",
                "pauta: 1\nname: raw.orders\nexternal: true\n\
                 columns: {id: int64, order_date: date}\n",
            ),
        ] {
            let path = root.join(path);
            files.create_dir_all(path.parent().unwrap()).unwrap();
            files.write(&path, text.as_bytes()).unwrap();
        }
        let ports = ReadPorts {
            files: &files,
            parser: &SimSqlParser::new(),
            python: None,
            database: None,
        };
        let project = read_project(&ports, root).unwrap();
        let given = ["ID", "Order Date"].map(|name| ResultColumn {
            name: name.to_owned(),
            data_type: "DATE".to_owned(),
        });
        let tables = Tables {
            raw: BTreeMap::from([("raw.orders".to_owned(), given.to_vec())]),
            models: BTreeMap::new(),
        };
        let named = BTreeMap::from([("order_date".to_owned(), "Order Date".to_owned())]);
        assert_eq!(tables.named(&project, "raw.orders"), named);
    }
}
