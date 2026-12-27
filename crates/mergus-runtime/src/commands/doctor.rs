//! `mergus doctor` (MG-REQ-1004): each setting and where its value comes from
//! (MG-REQ-1309); for each secret reference of the sources, and `pii_key` when a `[pii]`
//! decision pseudonymizes (MG-REQ-1033.1), which link of the resolution chain
//! answers (MG-REQ-1001), and never its value. When the project has a `.py` model, it reports
//! a machine that cannot confine its child (MG-REQ-0688.5). With `--source <name>`, it
//! also warns for each key or incremental column of that source without an index
//! (MG-REQ-0431).

use std::collections::BTreeMap;
use std::path::Path;

use crate::commands::diagnostic::index_diagnostic;
use mergus_adapter_ducklake::{Profile, ZoneStorage, zone_storage};
use mergus_contracts::generated::mergus_events_v1::{CommandResult, SecretReference};
use mergus_cycle::{CycleError, attach_source, secret_diagnostic};
use mergus_project::{Configuration, Layout, ModelLanguage, read_configuration, read_layout};
use mergus_publish::{MenuraError, semantic_model};
use mergus_security::{
    KEYCHAIN_SERVICE, PiiDecisions, Reference, SecretOrigin, SecretRef, pii_key_name,
};
use mergus_source::{InspectError, SourceCare, check_indexes};
use serde_json::Value;

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::metrics;
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::settings::{Origin, max_parallel};
use crate::commands::table::{ENV, SOURCE};
use crate::commands::validate::collect;
use crate::{Outcome, Setting};
use mergus_contracts::{Diagnostic, Text, Told, text};

/// The keys of a source that hold a secret reference (MG-REQ-1004.1).
const SECRET_KEYS: [&str; 2] = ["connection", "replica"];

/// Gives the value of each setting and of the storage of the zones, with its origin
/// (MG-REQ-1309), then where each secret reference the sources use resolves, sorted by name
/// (MG-REQ-1004.1). A file has no name: it is named `<source>.<key>`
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
) -> Result<Vec<Diagnostic>, CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(diagnostics);
    };
    let mut settings = settings(ports, invocation, &root, &configuration)?;
    settings.extend(menura(ports, &root, &mut diagnostics));
    let mut secrets = Vec::new();
    let places = ports.secrets(&root);
    for (name, (reference, key)) in references(ports.env, &configuration) {
        let origin = match places.origin(&reference, key) {
            Ok(origin) => Some(origin),
            Err(error) => {
                diagnostics.push(secret_diagnostic(&error));
                None
            }
        };
        secrets.push(secret(name, origin));
    }
    output.set_result(CommandResult {
        secrets: Some(secrets.clone()),
        ..no_result()
    });
    output.outcome(Outcome::Examined { settings, secrets })?;
    if let Some(layout) = collect(read_layout(ports.files, &root), &mut diagnostics)? {
        diagnostics.extend(confinement(ports, &layout)?);
    }
    if let Some(name) = invocation.value(SOURCE) {
        diagnostics.extend(indexes(ports, &root, &configuration, name)?);
    }
    Ok(diagnostics)
}

/// Each value the project at `root` works with, and its origin: the environment,
/// `max_parallel`, and the profile, the location and the catalog of each zone, as the
/// environment sees them (MG-REQ-1309). A catalog on a server is named by the reference of its
/// secret.
fn settings(
    ports: &Ports<'_>,
    invocation: &Invocation,
    root: &Path,
    configuration: &Configuration,
) -> Result<Vec<Setting>, CommandError> {
    let given = invocation.value(ENV).map(|_| Origin::Flag(ENV));
    let environment = given.unwrap_or(Origin::Default);
    let parallel = max_parallel(None, ports.environment, ports.files)?;
    let mut settings = vec![
        setting("environment", ports.env, environment.describe()),
        setting(
            "max_parallel",
            &parallel.value.to_string(),
            parallel.origin.describe(),
        ),
    ];
    let seen = mergus_cycle::seen(&ports.cycle(), root, configuration)
        .map_err(|error| CommandError::Internal(error.text()))?;
    for storage in zone_storage(&seen) {
        settings.extend(of_zone(ports.env, (configuration, &seen), &storage));
    }
    Ok(settings)
}

/// The Menura of the project at `root`: its version and its file, and where it comes from
/// (MG-REQ-0221.6); `None` for a project without metrics, which needs none. A machine without it
/// is told so: `doctor` downloads nothing. One that cannot be used is added to `diagnostics`.
fn menura(ports: &Ports<'_>, root: &Path, diagnostics: &mut Vec<Diagnostic>) -> Option<Setting> {
    let model = semantic_model(ports.files, root).ok()??;
    match metrics::menura(ports, root, &model, false) {
        Ok(found) => {
            let value = format!("{} ({})", found.version, found.program);
            Some(setting("menura", &value, found.origin.describe()))
        }
        Err(MenuraError::NotFound { .. }) => Some(setting(
            "menura",
            "none",
            text!("runtime-next-run-downloads"),
        )),
        Err(error) => {
            diagnostics.push(Diagnostic::of_code(
                error.code(),
                Text::verbatim(error.to_string()),
            ));
            None
        }
    }
}

/// The profile, the location and the catalog of the zone `storage` of the environment `name`,
/// and their origin in `configuration`, which the environment sees as `seen`.
fn of_zone(
    name: &str,
    (configuration, seen): (&Configuration, &Configuration),
    storage: &ZoneStorage,
) -> [Setting; 3] {
    let zone = storage.zone.name();
    let (table, origin) = declared(name, configuration, zone);
    let is_own = seen.project.value.get(zone) != Some(table);
    let origin = if is_own {
        text!("runtime-the-environment", name)
    } else {
        origin
    };
    let profile = match storage.profile {
        Profile::Local => "local",
        Profile::Shared => "shared",
        Profile::Cloud => "cloud",
    };
    let is_written = !is_own && table.get("catalog").is_some();
    let catalog = if is_written {
        origin.clone()
    } else {
        Origin::Default.describe()
    };
    [
        setting(&format!("{zone}.profile"), profile, origin.clone()),
        setting(&format!("{zone}.location"), &storage.location, origin),
        setting(&format!("{zone}.catalog"), storage.catalog.name(), catalog),
    ]
}

/// The setting `name`, whose `value` comes from `origin`.
fn setting(name: &str, value: &str, origin: Text) -> Setting {
    Setting {
        name: name.to_owned(),
        value: value.to_owned(),
        origin,
    }
}

/// The table of `zone` that `project.toml` gives the environment `name`, and which section of
/// the file it is: that of the environment before the project's.
fn declared<'c>(name: &str, configuration: &'c Configuration, zone: &str) -> (&'c Value, Text) {
    let project = &configuration.project;
    let file = &project.path;
    let sections = project.value.get("environments");
    let own = sections.and_then(|sections| sections.get(name)?.get(zone));
    match own {
        Some(table) => (table, text!("runtime-environment-section", name, file)),
        None => (
            project.value.get(zone).unwrap_or(&Value::Null),
            text!("runtime-file", file),
        ),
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
fn confinement(ports: &Ports<'_>, layout: &Layout) -> Result<Option<Diagnostic>, CommandError> {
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
            Some(code) => Ok(Some(Diagnostic::of_code(
                code,
                Text::verbatim(error.to_string()),
            ))),
            None => Err(CommandError::Unreadable(error.text())),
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
) -> Result<Vec<Diagnostic>, CommandError> {
    let source = configuration
        .sources
        .iter()
        .find(|source| source.name == name)
        .ok_or_else(|| {
            let sources = configuration.sources.iter();
            CycleError::unknown("source", name, sources.map(|source| source.name.as_str()))
        })?;
    let care = SourceCare::of(source, ports.env);
    let mut attached = match attach_source(&ports.cycle(), ports.database, (root, source, &care)) {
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
            .map(|warning| index_diagnostic(warning, &source.file.path))
            .collect()),
        Err(error) => {
            let error = InspectError::Unreadable {
                source_name: name.to_owned(),
                detail: Text::verbatim(error.to_string()),
            };
            Ok(vec![Diagnostic::of_code(
                error.code(),
                Text::verbatim(error.to_string()),
            )])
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
