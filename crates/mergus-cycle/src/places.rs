//! Where the parts of a project may be (MG-REQ-0538.4): never in the folder of its code, nor where
//! another project works, nor, for a catalog in SQLite, in a folder of the network
//! (MG-REQ-0532.2). Data in a folder of the network is only warned of (MG-REQ-0528).

use std::path::{Path, PathBuf};

use mergus_contracts::{Diagnostic, Text, text};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, EntryKind,
    FileSystem, PortError, SqlValue, message, quote_identifier, sql,
};
use mergus_project::{CODE, Catalog, Configuration, plain};
use serde_json::{Value, json};

/// The code of the warning of data or files in a folder of the network.
const NETWORK_FOLDER: &str = "MG-0510";

/// The code of a SQLite catalog in a folder of the network.
const NETWORK_CATALOG: &str = "MG-0511";

/// The code of a place that another project uses.
const OTHER_PROJECT: &str = "MG-0513";

/// The code of a place that cannot be used: in the folder of the code, or not writable.
const UNUSABLE: &str = "MG-0514";

/// The file that says, in a place outside the folder of a project, whose it is.
const MARKER: &str = "mergus-project.json";

/// The key of the name of the project in [`MARKER`].
const NAME: &str = "project";

/// The places of the project at `root` that its configuration names, with their keys in
/// `project.toml`. An object store is not a folder.
fn places(root: &Path, configuration: &Configuration) -> Vec<(&'static str, PathBuf)> {
    let warehouse = configuration.warehouse(root);
    let object_store = warehouse.in_object_store();
    let mut places = vec![("warehouse.location", warehouse.location)];
    if !object_store {
        places.push(("warehouse.data", warehouse.data));
    }
    places.push(("files.location", configuration.files(root)));
    places
}

/// The problems of the places of the project at `root` with `configuration`, read only: those that
/// refuse it, and the warnings of a folder of the network.
#[must_use]
pub fn check_places(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Vec<Diagnostic> {
    let code = plain(&root.join(CODE));
    let in_sqlite = matches!(
        configuration.warehouse(root).catalog,
        Catalog::Sqlite { .. }
    );
    let mut found = Vec::new();
    for (key, place) in places(root, configuration) {
        let shown = &place.display().to_string();
        if place.starts_with(&code) {
            found.push(refusal(
                UNUSABLE,
                text!("cycle-place-in-code", key, place = shown),
                text!("cycle-move-out-of-code"),
            ));
            continue;
        }
        if let Some(file) = a_file_of(files, &place) {
            found.push(not_writable(
                key,
                &place,
                text!("cycle-place-is-a-file", file = file.display()),
            ));
            continue;
        }
        if let Some(kind) = files.disk(&place).network {
            found.extend(on_the_network(key, shown, &kind, in_sqlite));
        }
        if !place.starts_with(plain(root))
            && let Some(other) = owner(files, &place).filter(|name| name != configuration.name())
        {
            found.push(other_project(shown, &other, configuration));
        }
    }
    found
}

/// What there is to say of `place`, named by `key`, in a folder of the network of `kind`: a
/// catalog is refused there when it is `in_sqlite`, and the rest is warned of.
fn on_the_network(key: &str, place: &str, kind: &str, in_sqlite: bool) -> Option<Diagnostic> {
    if key != "warehouse.location" {
        let message = text!("cycle-network-folder", key, place, kind);
        return Some(Diagnostic {
            warning: true,
            ..Diagnostic::of_code(NETWORK_FOLDER, message)
        });
    }
    in_sqlite.then(|| {
        refusal(
            NETWORK_CATALOG,
            text!("cycle-network-catalog", place, kind),
            text!("cycle-keep-catalog-here"),
        )
    })
}

/// The part of the path of `place` that is a file, where a folder has to be.
fn a_file_of<'p>(files: &dyn FileSystem, place: &'p Path) -> Option<&'p Path> {
    place.ancestors().find(|part| {
        let entry = files.entry(part);
        entry.is_ok_and(|entry| entry.kind == EntryKind::File)
    })
}

/// The refusal of `place`, named by `key`, where Mergus cannot write because of `error`.
fn not_writable(key: &str, place: &Path, error: Text) -> Diagnostic {
    refusal(
        UNUSABLE,
        text!(
            "cycle-place-not-writable",
            key,
            place = place.display(),
            error
        ),
        text!("cycle-let-mergus-write"),
    )
}

/// The keys of the places of the project at `root` that only the disk protects, when their disk is
/// not encrypted or it cannot be told, which is `None` (MG-REQ-0543.4): a catalog in SQLite, data
/// that is not encrypted, and the files.
#[must_use]
pub fn disks_to_tell(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Vec<(&'static str, Option<bool>)> {
    let warehouse = configuration.warehouse(root);
    let in_sqlite = matches!(warehouse.catalog, Catalog::Sqlite { .. });
    places(root, configuration)
        .into_iter()
        .filter(|(key, _)| match *key {
            "warehouse.location" => in_sqlite,
            "warehouse.data" => !warehouse.encrypted,
            _ => true,
        })
        .map(|(key, place)| (key, files.disk(&place).encrypted))
        .filter(|(_, encrypted)| *encrypted != Some(true))
        .collect()
}

/// Checks that Mergus can write in each place of the project at `root`, and writes in those outside
/// its folder whose they are (MG-REQ-0538.4). A place that is optional is not made
/// (MG-REQ-0538.2). For a run, after [`check_places`].
#[must_use]
pub fn claim_places(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Vec<Diagnostic> {
    let inside = plain(root);
    let mut found = Vec::new();
    for (key, place) in places(root, configuration) {
        let outside = !place.starts_with(&inside);
        if !outside && key != "warehouse.location" {
            continue;
        }
        let claimed = if outside && key != "warehouse.location" {
            claim(files, &place, configuration.name())
        } else {
            probe(files, &place)
        };
        if let Err(error) = claimed {
            found.push(not_writable(key, &place, error.text()));
        }
    }
    if found.is_empty() {
        // Another project may have come to the same place at once.
        found.extend(check_places(files, root, configuration));
        found.retain(|problem| !problem.warning);
    }
    found
}

/// Writes in `place` that it is of the project `name`, when nothing says it yet.
fn claim(files: &dyn FileSystem, place: &Path, name: &str) -> Result<(), PortError> {
    if owner(files, place).is_some() {
        return probe(files, place);
    }
    files.create_dir_all(place)?;
    let marker = json!({ NAME: name }).to_string();
    files.write_new(&place.join(MARKER), marker.as_bytes())
}

/// Writes a file in `place` and removes it.
fn probe(files: &dyn FileSystem, place: &Path) -> Result<(), PortError> {
    let file = place.join(".mergus-probe");
    files.create_dir_all(place)?;
    files.write(&file, b"")?;
    files.remove_file(&file)
}

/// The name of the project that `place` says it is of.
fn owner(files: &dyn FileSystem, place: &Path) -> Option<String> {
    let marker = files.read(&place.join(MARKER)).ok()?;
    let marker: Value = serde_json::from_slice(&marker).ok()?;
    Some(marker.get(NAME)?.as_str()?.to_owned())
}

/// Writes in the PostgreSQL store `catalog` that it is of the project of `configuration`, when it
/// says none, and refuses the one of another project (MG-REQ-0532.3).
///
/// # Errors
///
/// Fails as the database does.
pub(crate) fn claim_store(
    database: &dyn Database,
    catalog: &DuckLakeCatalog,
    configuration: &Configuration,
) -> Result<Option<Diagnostic>, PortError> {
    let mut connection = database.connect(&DatabaseLocation::InMemory)?;
    let access = DuckLakeAccess {
        read_only: false,
        snapshot: None,
    };
    match connection.attach_ducklake(catalog, &access) {
        // The data of another project is elsewhere: it is asked whose it is all the same.
        Err(PortError::OtherDataPath { remembered, .. }) => {
            let there = DuckLakeCatalog {
                data_path: remembered,
                ..catalog.clone()
            };
            connection.attach_ducklake(&there, &access)?;
        }
        attached => attached?,
    }
    let store = quote_identifier(&catalog.alias);
    connection.execute(
        &sql!("CREATE SCHEMA IF NOT EXISTS {store}.mergus", store),
        &[],
    )?;
    connection.execute(
        &sql!(
            "CREATE TABLE IF NOT EXISTS {store}.mergus.project (name VARCHAR)",
            store
        ),
        &[],
    )?;
    connection.execute(
        &sql!(
            "INSERT INTO {store}.mergus.project SELECT ? \
             WHERE NOT EXISTS (SELECT 1 FROM {store}.mergus.project)",
            store
        ),
        &[SqlValue::Text(configuration.name().to_owned())],
    )?;
    let name = first_text(
        connection.as_mut(),
        &sql!("SELECT min(name) FROM {store}.mergus.project", store),
    )?;
    let other = name.filter(|name| name != configuration.name());
    let place = configuration_name(catalog);
    Ok(other.map(|other| other_project(&place, &other, configuration)))
}

/// The database of `catalog`, without its user nor its password.
fn configuration_name(catalog: &DuckLakeCatalog) -> String {
    mergus_adapter_ducklake::manifest_location(catalog)
}

fn first_text(
    connection: &mut dyn DatabaseConnection,
    query: &mergus_ports::SqlText,
) -> Result<Option<String>, PortError> {
    use arrow::array::{Array as _, AsArray as _};
    let batches = connection.query_arrow(query, &[])?;
    let Some(batch) = batches.iter().find(|batch| batch.num_rows() > 0) else {
        return Ok(None);
    };
    let texts = batch
        .column(0)
        .as_string_opt::<i32>()
        .ok_or_else(|| PortError::Failed(message!("cycle-no-project-name")))?;
    Ok((!texts.is_null(0)).then(|| texts.value(0).to_owned()))
}

/// The refusal of `place`, which is of the project `other`.
fn other_project(place: &str, other: &str, configuration: &Configuration) -> Diagnostic {
    refusal(
        OTHER_PROJECT,
        text!(
            "cycle-place-of-another-project",
            place,
            other,
            name = configuration.name()
        ),
        text!("cycle-choose-another-place", other),
    )
}

fn refusal(code: &'static str, message: Text, hint: Text) -> Diagnostic {
    Diagnostic {
        hint: Some(hint),
        ..Diagnostic::of_code(code, message)
    }
}
