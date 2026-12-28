//! The columns no run can carry, found before anything runs (MG-REQ-0604.3).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mergus_adapter_ducklake::{Catalog, Zone, zone_storage};
use mergus_contracts::Diagnostic;
use mergus_load::raw_off_sources;
use mergus_plan::PlanRequest;
use mergus_ports::ResultColumn;
use mergus_project::{
    Configuration, ReadModel, ReadProject, RunParameters, SchemaSession, read_sql_step,
};

use super::{WorkContext, carried, loaded_inputs, stored_columns};
use crate::planning::unknown_tokens;
use crate::{CyclePorts, plan_project};

/// The diagnostics of the columns of the `.sql` models of `project`, as its environment sees it,
/// that no run can carry, as a run gives them, before anything runs (MG-REQ-0604.3): what
/// `validate`, `plan` and `dev` add. Each model is described against empty tables, a raw one with
/// the columns of its last load. A model that reads what is not known yet, or that DuckDB cannot
/// describe, is left to the run. Raw is not read when its catalog is on a server, unless
/// `on_server`: `validate` connects to none.
pub fn uncarried_columns(
    ports: &CyclePorts<'_>,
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
    ports: &CyclePorts<'_>,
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
    ports: &CyclePorts<'_>,
    project: &ReadProject,
    on_server: bool,
) -> Option<BTreeMap<String, Vec<ResultColumn>>> {
    let off = raw_off_sources(&project.configuration);
    let mut project = project.clone();
    let sources = &mut project.configuration.sources;
    sources.retain(|source| !off.contains(&source.name.as_str()));
    if !reads_raw(&project.configuration, on_server) {
        return None;
    }
    let names = project.models.iter().map(|it| it.options.name.clone());
    let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ports.env, names.collect());
    request.versions = unknown_tokens(&project);
    let plan = plan_project(&project, &request, &BTreeSet::new()).ok()?;
    let context = WorkContext {
        ports: ports.clone(),
        database: ports.database?,
        python: None,
        scratch: PathBuf::new(),
        parameters: RunParameters::default(),
    };
    let inputs = loaded_inputs(&context, &project, &plan).ok()?;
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

    use mergus_ports::FileSystem;
    use mergus_project::read_configuration;
    use mergus_sim::SimFileSystem;

    use super::reads_raw;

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
        let served =
            "\"cloud\"\nlocation = \"s3://lake/raw\"\ncatalog = { secret = \"raw_catalog\" }";
        assert_eq!(read(local, Some(erp)), [true, true]);
        assert_eq!(read(served, Some(erp)), [false, true]);
        assert_eq!(read(local, None), [false, false]);
    }
}
