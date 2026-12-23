//! The types of the columns of a model's result (MG-REQ-0604): the ones a run holds them in,
//! their Arrow schema, which the DuckDB engine needs declared before a segment runs, and the
//! columns no run can carry, found before anything runs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use arrow::datatypes::{Field, Schema, SchemaRef};
use mergus_adapter_ducklake::{Catalog, Zone, zone_storage};
use mergus_cycle::plan_project;
use mergus_load::keeps_raw;
use mergus_plan::PlanRequest;
use mergus_ports::ResultColumn;
use mergus_ports::types::{change, held};
use mergus_project::{
    Configuration, ReadModel, ReadProject, RunParameters, SchemaSession, read_sql_step,
};

use crate::diagnostic::{Diagnostic, Location};
use crate::environment;
use crate::execution::stages::unknown;
use crate::inputs::loaded_inputs;
use crate::numbering::stored_columns;
use crate::run::Ports;
use crate::work::Context;

/// The code of a column of a type the result of a model cannot have (MG-REQ-0604.3).
const UNCARRIED: &str = "MG-0657";

/// The Arrow schema of `columns`, every column nullable.
///
/// # Errors
///
/// Fails with the first column whose type a run cannot carry, as `(name, type)`: [`carried`]
/// refused it before.
pub(crate) fn schema(columns: &[ResultColumn]) -> Result<SchemaRef, (String, String)> {
    let mut fields = Vec::with_capacity(columns.len());
    for column in columns {
        let (_, data_type) = held(&column.data_type)
            .ok_or_else(|| (column.name.clone(), column.data_type.clone()))?;
        fields.push(Field::new(&column.name, data_type, true));
    }
    Ok(Arc::new(Schema::new(fields)))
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

/// The diagnostics of the columns of the `.sql` models of `project` that no run can carry, as
/// a run gives them, before anything runs (MG-REQ-0604.3): what `validate`, `plan` and `dev`
/// add. Each model is described against empty tables, a raw one with the columns of its last
/// load. A model that reads what is not known yet, or that DuckDB cannot describe, is left to
/// the run. Raw is not read when its catalog is on a server, unless `on_server`: `validate`
/// connects to none.
pub(crate) fn uncarried_columns(
    ports: &Ports<'_>,
    project: &ReadProject,
    on_server: bool,
) -> Vec<Diagnostic> {
    let known = project.known();
    let Some(database) = ports.database else {
        return Vec::new();
    };
    let Ok(mut session) = SchemaSession::open(database, project.macros.texts().as_slice()) else {
        return Vec::new();
    };
    // A table that cannot be added is one its readers do not find, which leaves them out.
    for (reference, columns) in outside(ports, project, on_server) {
        let _ = session.add(&reference, &columns);
    }
    let mut refused = Vec::new();
    for model in in_order(&project.models) {
        let path = &model.options.path;
        if !path.ends_with(".sql") {
            continue;
        }
        let step = read_sql_step(path, model.code.as_bytes(), &known, ports.sql_parser);
        let Ok(columns) = step.and_then(|step| session.describe(&step)) else {
            continue;
        };
        let name = &model.options.name;
        let columns = stored_columns(name, name, columns, &mut Vec::new());
        match carried(model, columns) {
            Ok(columns) => {
                let _ = session.add(name, &columns);
            }
            Err(found) => refused.extend(found),
        }
    }
    refused
}

/// `models`, each after the ones it reads; those of a cycle are left out.
fn in_order(models: &[ReadModel]) -> Vec<&ReadModel> {
    let mut waiting: Vec<&ReadModel> = models.iter().collect();
    let mut ordered = Vec::with_capacity(models.len());
    while !waiting.is_empty() {
        let names: BTreeSet<&str> = waiting.iter().map(|it| it.options.name.as_str()).collect();
        let (ready, later): (Vec<_>, Vec<_>) = waiting
            .iter()
            .partition(|it| !it.inputs.iter().any(|input| names.contains(input.as_str())));
        if ready.is_empty() {
            break;
        }
        ordered.extend(ready);
        waiting = later;
    }
    ordered
}

/// The columns of the tables the models of `project` read that are not models: its seeds, and
/// the raw tables of its sources as their last loads left them. Nothing is loaded, and no
/// source is opened: a table read in place is not known.
fn outside(
    ports: &Ports<'_>,
    project: &ReadProject,
    on_server: bool,
) -> BTreeMap<String, Vec<ResultColumn>> {
    let seeds = &project.seeds.seeds;
    let mut found: BTreeMap<String, Vec<ResultColumn>> = seeds
        .iter()
        .map(|seed| (seed.table(), seed.columns.clone()))
        .collect();
    found.extend(last_loaded(ports, project, on_server).unwrap_or_default());
    found
}

/// The columns of the raw tables of `project` as the last loads left them, when they can be
/// read.
fn last_loaded(
    ports: &Ports<'_>,
    project: &ReadProject,
    on_server: bool,
) -> Option<BTreeMap<String, Vec<ResultColumn>>> {
    let mut project = project.clone();
    project.configuration = environment::seen(ports, &project.root, &project.configuration).ok()?;
    project.configuration.sources.retain(keeps_raw);
    if !reads_raw(&project.configuration, on_server) {
        return None;
    }
    let names = project.models.iter().map(|it| it.options.name.clone());
    let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ports.env, names.collect());
    request.versions = unknown(&project);
    let plan = plan_project(&project, &request, &BTreeSet::new()).ok()?;
    let context = Context {
        ports,
        database: ports.database?,
        python: None,
        scratch: PathBuf::new(),
        parameters: RunParameters::default(),
    };
    let inputs = loaded_inputs(&context, &project, &plan).ok()?.ok()?;
    Some(inputs.columns().clone())
}

/// Whether the raw of `configuration` is read: it has a source, and its catalog is not on a
/// server unless `on_server`.
fn reads_raw(configuration: &Configuration, on_server: bool) -> bool {
    let storages = zone_storage(configuration);
    let raw = storages.iter().find(|storage| storage.zone == Zone::Raw);
    let served = raw.is_some_and(|raw| matches!(raw.catalog, Catalog::Postgres { .. }));
    !configuration.sources.is_empty() && (on_server || !served)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use arrow::datatypes::DataType;
    use mergus_ports::{FileSystem, ResultColumn};
    use mergus_project::read_configuration;
    use mergus_sim::SimFileSystem;

    use super::{reads_raw, schema};

    /// `validate` connects to no server, and a project without a source has no raw.
    #[test]
    fn mg_req_0604_3_raw_on_a_server_is_read_only_by_the_commands_that_connect() {
        let read = |raw: &str, source: Option<&str>| {
            let files = SimFileSystem::new();
            let root = Path::new("/shop");
            files.create_dir_all(&root.join("sources")).unwrap();
            let project = format!("name = \"shop\"\n\n[raw]\nprofile = {raw}\n");
            let path = root.join("project.toml");
            files.write(&path, project.as_bytes()).unwrap();
            if let Some(source) = source {
                let path = root.join("sources/erp.toml");
                files.write(&path, source.as_bytes()).unwrap();
            }
            let configuration = read_configuration(&files, root).unwrap();
            [false, true].map(|on_server| reads_raw(&configuration, on_server))
        };
        let erp = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\n\
                   [tables.customers]\nkey = \"id\"\n";
        let local = "\"local\"\nlocation = \"lake/raw\"\ncatalog = \"lake/raw.ducklake\"";
        let served = "\"cloud\"\nlocation = \"s3://lake/raw\"\ncatalog = \"secret:raw_catalog\"";
        assert_eq!(read(local, Some(erp)), [true, true]);
        assert_eq!(read(served, Some(erp)), [false, true]);
        assert_eq!(read(local, None), [false, false]);
    }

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
