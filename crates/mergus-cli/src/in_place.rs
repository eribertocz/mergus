//! The sources a `.sql` model reads in place, those with `raw = false`, attached read-only in
//! its segment and read as `raw.<source>__<table>` (MG-REQ-0517.1).
//!
//! A model that reads such a source and raw too gets the raw catalog under [`RAW_IN_PLACE`]:
//! its tables become views of `raw.<table>` like those of the sources, so that `raw` names
//! one schema only.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_cycle::{InPlace, InPlaceFile, InPlacePostgres, InPlaceTable};
use mergus_load::{RawOffTable, SqlCatalog};
use mergus_ports::verified_connection;
use mergus_project::{ReadModel, ReadProject, Source};
use mergus_security::{ExposeSecret, Reference};
use mergus_source::SourceCare;

use crate::care::extraction_key;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::run::Ports;

/// The name the raw catalog is attached as in a segment that also reads a source in place.
pub(crate) const RAW_IN_PLACE: &str = "mergus_raw";

/// The code of a PostgreSQL connection that does not verify TLS (MG-REQ-1052.1).
const UNVERIFIED_TLS: &str = "MG-1013";

/// The prefix of the name a source read in place is attached as in a segment: followed by the
/// source's name, which is unique, it never equals `raw`, [`RAW_IN_PLACE`] or `memory`.
const SOURCE_ALIAS_PREFIX: &str = "mergus_source_";

/// The name the source `name` is attached as in a segment that reads it in place.
fn source_alias(name: &str) -> String {
    format!("{SOURCE_ALIAS_PREFIX}{name}")
}

/// The tables of `raw_off` that `model` reads.
pub(crate) fn read_in_place<'r>(
    model: &ReadModel,
    raw_off: &'r [RawOffTable],
) -> Vec<&'r RawOffTable> {
    let inputs: BTreeSet<String> = model
        .inputs
        .iter()
        .map(|input| input.to_lowercase())
        .collect();
    raw_off
        .iter()
        .filter(|table| inputs.contains(&table.table))
        .collect()
}

/// What `model`, which reads the tables `off` in place and the raw catalogs `catalogs`,
/// attaches in its segment: each source of `off`, then the catalogs under [`RAW_IN_PLACE`]
/// with each other raw table it reads as a view. Returns the diagnostic of a secret that
/// does not resolve.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a source of `off` the project does not declare as a
/// database read by DuckDB.
pub(crate) fn in_place(
    ports: &Ports<'_>,
    project: &ReadProject,
    model: &ReadModel,
    off: &[&RawOffTable],
    catalogs: Vec<SqlCatalog>,
) -> Result<Result<(InPlace, Vec<SqlCatalog>), Diagnostic>, CliError> {
    let mut attached = InPlace::default();
    let mut aliases: Vec<(String, String)> = Vec::new();
    for table in off {
        let alias = match aliases.iter().find(|(source, _)| *source == table.source) {
            Some((_, alias)) => alias.clone(),
            None => {
                let alias = match attach(ports, project, &table.source, &mut attached)? {
                    Ok(alias) => alias,
                    Err(diagnostic) => return Ok(Err(diagnostic)),
                };
                aliases.push((table.source.clone(), alias.clone()));
                alias
            }
        };
        attached.tables.push(InPlaceTable {
            name: unqualified(&table.table),
            alias,
            table: table.source_table.clone(),
        });
    }
    if off.is_empty() {
        return Ok(Ok((attached, catalogs)));
    }
    attached.tables.extend(raw_views(model, off));
    let catalogs = catalogs
        .into_iter()
        .map(|mut catalog| {
            catalog.catalog.alias = RAW_IN_PLACE.to_owned();
            catalog
        })
        .collect();
    Ok(Ok((attached, catalogs)))
}

/// A view of each table of the raw catalog `model` reads, other than the tables `off` it
/// reads in place.
fn raw_views(model: &ReadModel, off: &[&RawOffTable]) -> Vec<InPlaceTable> {
    let read: BTreeSet<&str> = off.iter().map(|table| table.table.as_str()).collect();
    model
        .inputs
        .iter()
        .map(|input| input.to_lowercase())
        .filter(|input| crate::work::is_raw(input) && !read.contains(input.as_str()))
        .map(|input| {
            let name = unqualified(&input);
            InPlaceTable {
                table: name.clone(),
                name,
                alias: RAW_IN_PLACE.to_owned(),
            }
        })
        .collect()
}

/// `raw.<name>` without `raw.`.
fn unqualified(table: &str) -> String {
    table
        .split_once('.')
        .map_or(table, |(_, name)| name)
        .to_owned()
}

/// Adds the source `name` to `attached` and returns the alias its tables are read through,
/// [`source_alias`]: a DuckDB file at its `location`, or PostgreSQL with the value of its
/// extraction secret.
fn attach(
    ports: &Ports<'_>,
    project: &ReadProject,
    name: &str,
    attached: &mut InPlace,
) -> Result<Result<String, Diagnostic>, CliError> {
    let source = project
        .configuration
        .sources
        .iter()
        .find(|source| source.name == name)
        .ok_or_else(|| internal(format!("no source `{name}`")))?;
    let text = |key: &str| source.file.value.get(key).and_then(|value| value.as_str());
    if text("engine") == Some("duckdb") {
        let location = text("location")
            .ok_or_else(|| internal(format!("source `{name}` has no `location`")))?;
        let alias = source_alias(name);
        let path = project.root.join(location);
        attached.duckdb_files.push(InPlaceFile {
            source: name.to_owned(),
            alias: alias.clone(),
            path,
        });
        return Ok(Ok(alias));
    }
    Ok(postgres(ports, &project.root, source, attached)?.map(|()| source_alias(name)))
}

/// Adds the PostgreSQL source `source`, with the value of its extraction secret, to
/// `attached` as [`source_alias`], named in errors after the source and the reference of its
/// secret.
fn postgres(
    ports: &Ports<'_>,
    root: &Path,
    source: &Source,
    attached: &mut InPlace,
) -> Result<Result<(), Diagnostic>, CliError> {
    let care = SourceCare::of(source, ports.env);
    let reference = care
        .extraction_reference()
        .and_then(Reference::parse)
        .ok_or_else(|| internal(format!("source `{}` has no connection", source.name)))?;
    let value = match ports
        .secrets(root)
        .resolve(&reference, extraction_key(&care))
    {
        Ok(value) => value,
        Err(error) => return Ok(Err(Diagnostic::of_secret(&error))),
    };
    let connection = value.expose_secret().to_owned();
    // MG-REQ-1052.1: refused before connecting, with its own code; the port adds
    // `sslmode=verify-full` when it sets none.
    if let Err(error) = verified_connection(&connection) {
        let message = format!("source `{}`: {error}", source.name);
        return Ok(Err(Diagnostic::of_code(UNVERIFIED_TLS, message)));
    }
    let shown = format!(
        "`{}` (`{}`)",
        source.name,
        care.extraction_reference().unwrap_or_default()
    );
    attached.postgres.push(InPlacePostgres {
        source: source.name.clone(),
        postgres: care.postgres_source(&source_alias(&source.name), connection),
        shown,
    });
    Ok(Ok(()))
}

/// A defect of Mergus.
fn internal(message: String) -> CliError {
    CliError::Internal(message)
}
