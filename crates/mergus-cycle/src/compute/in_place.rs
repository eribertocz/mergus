//! The sources a model reads in place, those with `raw = false`, attached read-only in its
//! segment, or in that of each such input of a `.py` model, and read as `raw.<source>__<table>` (MG-REQ-0517.1).
//!
//! The tables a model reads of the store are views of `raw.<table>` like those of the sources, so
//! that `raw` names one schema, whatever name the store is attached as.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_adapter_ducklake::STORE;
use mergus_contracts::{Diagnostic, Text, text};
use mergus_load::{RAW, RawOffTable};
use mergus_ports::verified_connection;
use mergus_project::{ReadProject, Source};
use mergus_security::{ExposeSecret, Reference};
use mergus_source::SourceCare;

use super::is_raw;
use super::source::extraction_key;
use crate::{
    CycleError, CyclePorts, InPlace, InPlaceFile, InPlacePostgres, InPlaceTable, Stop,
    secret_diagnostic,
};

/// The code of a PostgreSQL connection that does not verify TLS (MG-REQ-1052.1).
const UNVERIFIED_TLS: &str = "MG-1013";

/// The prefix of the name a source read in place is attached as in a segment: followed by the
/// source's name, which is unique, it never equals [`STORE`] or `memory`.
const SOURCE_ALIAS_PREFIX: &str = "mergus_source_";

/// The name the source `name` is attached as in a segment that reads it in place.
fn source_alias(name: &str) -> String {
    format!("{SOURCE_ALIAS_PREFIX}{name}")
}

/// The tables of `raw_off` among `inputs`.
pub(crate) fn read_in_place<'r>(
    inputs: &[String],
    raw_off: &'r [RawOffTable],
) -> Vec<&'r RawOffTable> {
    let inputs: BTreeSet<String> = inputs.iter().map(|input| input.to_lowercase()).collect();
    raw_off
        .iter()
        .filter(|table| inputs.contains(&table.table))
        .collect()
}

/// What a segment that reads `inputs` attaches and the tables it reads as `raw.<name>`: each
/// source of the tables `off` of them, and those of the store when it `reads_store`.
///
/// # Errors
///
/// Stops with the diagnostic of a secret that does not resolve, and with [`CycleError::Internal`]
/// for a source of `off` the project does not declare as a database read by DuckDB.
pub(crate) fn in_place(
    ports: &CyclePorts<'_>,
    project: &ReadProject,
    inputs: &[String],
    off: &[&RawOffTable],
    reads_store: bool,
) -> Result<InPlace, Stop> {
    let mut attached = InPlace::default();
    let mut aliases: Vec<(String, String)> = Vec::new();
    for table in off {
        let alias = match aliases.iter().find(|(source, _)| *source == table.source) {
            Some((_, alias)) => alias.clone(),
            None => {
                let alias = attach(ports, project, &table.source, &mut attached)?;
                aliases.push((table.source.clone(), alias.clone()));
                alias
            }
        };
        attached.tables.push(InPlaceTable {
            name: unqualified(&table.table),
            place: vec![alias, table.source_table.clone()],
        });
    }
    if reads_store {
        attached.tables.extend(raw_views(inputs, off));
    }
    Ok(attached)
}

/// The table of the store of each raw table of `inputs`, other than the tables `off`, read in
/// place.
fn raw_views(inputs: &[String], off: &[&RawOffTable]) -> Vec<InPlaceTable> {
    let read: BTreeSet<&str> = off.iter().map(|table| table.table.as_str()).collect();
    inputs
        .iter()
        .map(|input| input.to_lowercase())
        .filter(|input| is_raw(input) && !read.contains(input.as_str()))
        .map(|input| {
            let name = unqualified(&input);
            InPlaceTable {
                place: vec![STORE.to_owned(), RAW.to_owned(), name.clone()],
                name,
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
    ports: &CyclePorts<'_>,
    project: &ReadProject,
    name: &str,
    attached: &mut InPlace,
) -> Result<String, Stop> {
    let source = project
        .configuration
        .sources
        .iter()
        .find(|source| source.name == name)
        .ok_or_else(|| internal(text!("cycle-no-source", name)))?;
    let text = |key: &str| source.file.value.get(key).and_then(|value| value.as_str());
    if text("engine") == Some("duckdb") {
        let location =
            text("location").ok_or_else(|| internal(text!("cycle-source-no-location", name)))?;
        let alias = source_alias(name);
        let path = project.root.join(location);
        attached.duckdb_files.push(InPlaceFile {
            source: name.to_owned(),
            alias: alias.clone(),
            path,
        });
        return Ok(alias);
    }
    postgres(ports, &project.root, source, attached)?;
    Ok(source_alias(name))
}

/// Adds the PostgreSQL source `source`, with the value of its extraction secret, to
/// `attached` as [`source_alias`], named in errors after the source and the reference of its
/// secret.
fn postgres(
    ports: &CyclePorts<'_>,
    root: &Path,
    source: &Source,
    attached: &mut InPlace,
) -> Result<(), Stop> {
    let care = SourceCare::of(source, ports.env);
    let reference = care
        .extraction_reference()
        .and_then(Reference::parse)
        .ok_or_else(|| internal(text!("cycle-source-no-connection", name = &source.name)))?;
    let value = ports
        .secrets(root)
        .resolve(&reference, extraction_key(&care))
        .map_err(|error| secret_diagnostic(&error))?;
    let connection = value.expose_secret().to_owned();
    // MG-REQ-1052.1: refused before connecting, with its own code; the port adds
    // `sslmode=verify-full` when it sets none.
    if let Err(error) = verified_connection(&connection) {
        let message = text!(
            "cycle-source-refused",
            name = &source.name,
            error = error.text::<Text, _>()
        );
        return Err(Diagnostic::of_code(UNVERIFIED_TLS, message).into());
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
    Ok(())
}

/// A defect of Mergus.
fn internal(message: Text) -> CycleError {
    CycleError::Internal(message)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use mergus_ports::real::RealSqlParser;
    use mergus_ports::{FileSystem as _, Timestamp};
    use mergus_project::read_configuration;
    use mergus_sim::{
        ClockFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimRandom,
    };

    use super::postgres;
    use crate::{CyclePorts, InPlace};

    /// A `PostgreSQL` source is attached with the value of its secret, and named without it.
    #[test]
    fn mg_req_0517_1_postgres_is_attached_with_its_secret() {
        let root = Path::new("/work/shop");
        let files = SimFileSystem::new();
        files.create_dir_all(&root.join("code/sources")).unwrap();
        let project = b"name = \"shop\"\n";
        files
            .write(&root.join("code/project.toml"), project)
            .unwrap();
        let source = b"kind = \"database\"\nengine = \"postgresql\"\n\
                       connection = { secret = \"till\" }\nraw = false\n[tables.sales]\n";
        files
            .write(&root.join("code/sources/till.toml"), source)
            .unwrap();
        let secret = "host=localhost dbname=till";
        let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
        let clock = Arc::new(clock);
        let ports = CyclePorts {
            files: &files,
            environment: &SimEnvironment::default(),
            keychain: &SimKeychain::with_entries([("mergus", "till", secret)]),
            clock: clock.as_ref(),
            adapter_clock: Arc::clone(&clock) as _,
            random: &SimRandom::new(1),
            sql_parser: &RealSqlParser::new(),
            database: None,
            witness: None,
            env: "prod",
        };
        let sources = read_configuration(&files, root).unwrap().sources;
        let mut attached = InPlace::default();
        postgres(&ports, root, &sources[0], &mut attached).unwrap();
        let [found] = &attached.postgres[..] else {
            panic!("{} attached", attached.postgres.len());
        };
        assert_eq!(found.source, "till");
        assert_eq!(found.postgres.alias, "mergus_source_till");
        assert!(found.postgres.connection.starts_with(secret));
        assert!(found.shown.starts_with("`till` (`"), "{}", found.shown);
        assert!(!found.shown.contains(secret), "{}", found.shown);
    }
}
