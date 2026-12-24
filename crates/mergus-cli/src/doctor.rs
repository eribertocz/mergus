//! `mergus doctor` (MG-REQ-1004): each setting and where its value comes from
//! (MG-REQ-1309); for each secret reference of the sources, and `pii_key` when a `[pii]`
//! decision pseudonymizes (MG-REQ-1033.1), which link of the resolution chain
//! answers (MG-REQ-1001), and never its value. When the project has a `.py` model, it reports
//! a machine that cannot confine its child (MG-REQ-0688.5). With `--source <name>`, it
//! also warns for each key or incremental column of that source without an index
//! (MG-REQ-0431).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_adapter_ducklake::{Profile, zone_storage};
use mergus_contracts::generated::mergus_events_v1::{CommandResult, SecretReference};
use mergus_project::{
    Configuration, Layout, ModelLanguage, closest_name, read_configuration, read_layout,
};
use mergus_security::{
    KEYCHAIN_SERVICE, PiiDecisions, Reference, SecretOrigin, SecretRef, pii_key_name,
};
use mergus_source::{InspectError, SourceCare, check_indexes};
use serde_json::Value;

use crate::args::Invocation;
use crate::care::attach;
use crate::commands::{ENV, SOURCE};
use crate::diagnostic::Diagnostic;
use crate::environment;
use crate::error::CliError;
use crate::output::{Output, no_result};
use crate::project;
use crate::run::Ports;
use crate::settings::{Origin, max_parallel};
use crate::validate::collect;

/// The keys of a source that hold a secret reference (MG-REQ-1004.1).
const SECRET_KEYS: [&str; 2] = ["connection", "replica"];

/// Prints one line per value of the settings and of the storage of the zones, with its origin
/// (MG-REQ-1309), then one line per secret reference the sources use, sorted by name:
/// `<name>: <origin>`, the origin being `environment <variable>`, `keychain mergus/<name>` or `missing`
/// (MG-REQ-1004.1). A file has no name: its line is `<source>.<key>: file <path>`
/// (MG-REQ-1008.4). Each missing reference is returned as its diagnostic, every one
/// in the same pass (MG-REQ-1004.3). With `--source`, the index warnings of that source
/// follow (MG-REQ-0431), and before them the missing confinement of a project with a `.py` model
/// (MG-REQ-0688.5). It reads the project, the keychain and the source, and writes
/// nothing.
///
/// # Errors
///
/// Returns the diagnostics of the configuration when it is not valid; fails when the project
/// cannot be found or read, or `--source` names no source of the project.
pub(crate) fn doctor(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(diagnostics);
    };
    let mut report = values(ports, invocation, &root, &configuration)?;
    let mut secrets = Vec::new();
    let places = ports.secrets(&root);
    for (name, (reference, key)) in references(ports.env, &configuration) {
        let origin = match places.origin(&reference, key) {
            Ok(origin) => Some(origin),
            Err(error) => {
                diagnostics.push(Diagnostic::of_secret(&error));
                None
            }
        };
        let shown = origin
            .as_ref()
            .map_or_else(|| "missing".to_owned(), ToString::to_string);
        report.push_str(&format!("{name}: {shown}\n"));
        secrets.push(secret(name, origin));
    }
    output.set_result(CommandResult {
        secrets: Some(secrets),
        ..no_result()
    });
    output.report(&report)?;
    if let Some(layout) = collect(read_layout(ports.files, &root), &mut diagnostics)? {
        diagnostics.extend(confinement(ports, &layout)?);
    }
    if let Some(name) = invocation.value(SOURCE) {
        diagnostics.extend(indexes(ports, &root, &configuration, name)?);
    }
    Ok(diagnostics)
}

/// One line per value the project at `root` works with, `<name>: <value> (<origin>)`: the
/// environment, `max_parallel`, and the profile, the location and the catalog of each zone, as
/// the environment sees them (MG-REQ-1309). A catalog on a server is shown by the reference of
/// its secret.
fn values(
    ports: &Ports<'_>,
    invocation: &Invocation,
    root: &Path,
    configuration: &Configuration,
) -> Result<String, CliError> {
    let mut lines = String::new();
    let mut line = |name: &str, value: &str, origin: &str| {
        lines.push_str(&format!("{name}: {value} ({origin})\n"));
    };
    let given = invocation.value(ENV).map(|_| Origin::Flag(ENV));
    let origin = given.unwrap_or(Origin::Default).describe();
    line("environment", ports.env, &origin);
    let parallel = max_parallel(None, ports.environment, ports.files)?;
    let origin = parallel.origin.describe();
    line("max_parallel", &parallel.value.to_string(), &origin);
    let seen = environment::seen(ports, root, configuration)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    for storage in zone_storage(&seen) {
        let zone = storage.zone.name();
        let (table, origin) = declared(ports.env, configuration, zone);
        let is_own = seen.project.value.get(zone) != Some(table);
        let origin = if is_own {
            format!("the environment `{}`", ports.env)
        } else {
            origin
        };
        let profile = match storage.profile {
            Profile::Local => "local",
            Profile::Shared => "shared",
            Profile::Cloud => "cloud",
        };
        line(&format!("{zone}.profile"), profile, &origin);
        line(&format!("{zone}.location"), &storage.location, &origin);
        let is_written = !is_own && table.get("catalog").is_some();
        let from = Origin::Default.describe();
        let from = if is_written { origin } else { from };
        line(&format!("{zone}.catalog"), storage.catalog.name(), &from);
    }
    Ok(lines)
}

/// The table of `zone` that `project.toml` gives the environment `name`, and which section of
/// the file it is: that of the environment before the project's.
fn declared<'c>(name: &str, configuration: &'c Configuration, zone: &str) -> (&'c Value, String) {
    let project = &configuration.project;
    let file = format!("`{}`", project.path);
    let sections = project.value.get("environments");
    let own = sections.and_then(|sections| sections.get(name)?.get(zone));
    match own {
        Some(table) => (table, format!("`[environments.{name}]` of {file}")),
        None => (project.value.get(zone).unwrap_or(&Value::Null), file),
    }
}

/// Where the secret `name` resolves, as data, never its value (MG-REQ-0265).
fn secret(name: String, origin: Option<SecretOrigin>) -> SecretReference {
    let (origin, key) = match origin {
        Some(SecretOrigin::Environment { variable }) => ("environment", Some(variable)),
        Some(SecretOrigin::Keychain { account }) => {
            ("keychain", Some(format!("{KEYCHAIN_SERVICE}/{account}")))
        }
        Some(SecretOrigin::File { path }) => ("file", Some(path)),
        None => ("missing", None),
    };
    SecretReference {
        name,
        origin: origin.to_owned(),
        key,
    }
}

/// The diagnostic of a machine that cannot confine the child of the `.py` models of `layout`,
/// if it has any: a run would stop with it (MG-REQ-0688.5).
fn confinement(ports: &Ports<'_>, layout: &Layout) -> Result<Option<Diagnostic>, CliError> {
    let has_python = layout
        .models
        .iter()
        .any(|model| model.language == ModelLanguage::Python);
    if !has_python {
        return Ok(None);
    }
    match ports.process.confinement() {
        Ok(()) => Ok(None),
        Err(error) => match error.code() {
            Some(code) => Ok(Some(Diagnostic::of_code(code, error.to_string()))),
            None => Err(CliError::Unreadable(error.to_string())),
        },
    }
}

/// The index warnings of the source `name` of `configuration` (MG-REQ-0431), or the
/// diagnostic of why it could not be checked.
fn indexes(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
    name: &str,
) -> Result<Vec<Diagnostic>, CliError> {
    let source = configuration
        .sources
        .iter()
        .find(|source| source.name == name)
        .ok_or_else(|| CliError::UnknownName {
            kind: "source",
            given: name.to_owned(),
            closest: closest_name(
                name,
                configuration
                    .sources
                    .iter()
                    .map(|source| source.name.as_str()),
            )
            .map(str::to_owned),
        })?;
    let care = SourceCare::of(source, ports.env);
    let mut attached = match attach(ports, ports.database, (root, source, &care)) {
        Ok(Some(attached)) => attached,
        Ok(None) => return Ok(Vec::new()),
        Err(diagnostic) => return Ok(vec![*diagnostic]),
    };
    let checked = check_indexes(&mut attached, source);
    // The warnings are what doctor reports; the detach is a best effort.
    attached.connection.detach(&attached.alias).ok();
    match checked {
        Ok(warnings) => Ok(warnings
            .iter()
            .map(|warning| Diagnostic::of_index(warning, &source.file.path))
            .collect()),
        Err(error) => {
            let error = InspectError::Unreadable {
                source_name: name.to_owned(),
                detail: error.to_string(),
            };
            Ok(vec![Diagnostic::of_code(error.code(), error.to_string())])
        }
    }
}

/// Every secret reference the sources of `configuration` use, once each, by what names it, and
/// the key that holds it, with the pseudonym key of `environment` when a `[pii]` decision needs
/// it (MG-REQ-1033.1, MG-REQ-1033.4).
fn references(
    environment: &str,
    configuration: &Configuration,
) -> BTreeMap<String, (Reference, &'static str)> {
    let mut found = BTreeMap::new();
    for source in &configuration.sources {
        for key in SECRET_KEYS {
            let text = source.file.value.get(key).and_then(|value| value.as_str());
            let Some(reference) = text.and_then(Reference::parse) else {
                continue;
            };
            let name = match &reference {
                Reference::Name(secret) => secret.name().to_owned(),
                Reference::File(_) => format!("{}.{key}", source.name),
            };
            found.insert(name, (reference, key));
        }
    }
    let needed = configuration
        .sources
        .iter()
        .any(|source| PiiDecisions::of(source).needs_key(environment));
    let key = pii_key_name(environment);
    if needed && let Some(secret) = SecretRef::from_name(key) {
        found.insert(key.to_owned(), (Reference::Name(secret), key));
    }
    found
}
