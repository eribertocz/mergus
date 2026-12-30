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
use mergus_contracts::generated::mergus_events_v1::{CommandResult, SecretReference};
use mergus_cycle::{CycleError, attach_source, check_places, disks_to_tell, secret_diagnostic};
use mergus_ports::FileSystem;
use mergus_project::{
    Catalog, Configuration, Layout, ModelLanguage, read_configuration, read_layout,
};
use mergus_publish::{MenuraError, semantic_model};
use mergus_security::{
    KEYCHAIN_SERVICE, PiiDecisions, Reference, SecretOrigin, SecretRef, pii_key_name,
};
use mergus_source::{InspectError, SourceCare, check_indexes};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::metrics;
use crate::commands::moving;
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

/// Gives the value of each setting and of the places of the project, with its origin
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
    // MG-REQ-0528, MG-REQ-0532.2, MG-REQ-0538.4: where the parts of the project are.
    diagnostics.extend(check_places(ports.files, &root, &configuration));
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
/// `max_parallel`, and the places of its store and its files, as the environment sees them
/// (MG-REQ-1309).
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
    settings.extend(of_store(ports.env, root, (configuration, &seen)));
    settings.extend(disks(ports.files, root, &seen));
    for (place, size) in moving::former(ports, root, configuration) {
        let size = size.map_or_else(
            || text!("runtime-size-unknown"),
            |bytes| text!("runtime-bytes", bytes),
        );
        settings.push(setting("former catalog", &place, size));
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
            diagnostics.push(Diagnostic::of_code(error.code(), error.text()));
            None
        }
    }
}

/// Where the store of the project at `root` is, whether it is encrypted, and where the files are, as
/// the environment `name` sees them in `seen`, each with its origin in `configuration`. The
/// catalog on a server is named by the reference of its secret.
fn of_store(
    name: &str,
    root: &Path,
    (configuration, seen): (&Configuration, &Configuration),
) -> [Setting; 5] {
    let warehouse = seen.warehouse(root);
    let origin = |table: &str, key: &str| {
        if seen.own_store.is_some() && key != "encrypted" && table == "warehouse" {
            return text!("runtime-the-environment", name);
        }
        declared(name, configuration, (table, key))
    };
    let shown = |path: &Path| {
        let inside = path.strip_prefix(root).unwrap_or(path);
        inside.display().to_string()
    };
    let catalog = match &warehouse.catalog {
        Catalog::Sqlite { file } => shown(file),
        Catalog::Postgres { secret } => secret.clone(),
    };
    [
        setting(
            "warehouse.location",
            &shown(&warehouse.location),
            origin("warehouse", "location"),
        ),
        setting(
            "warehouse.catalog",
            &catalog,
            origin("warehouse", "catalog"),
        ),
        setting(
            "warehouse.data",
            &shown(&warehouse.data),
            origin("warehouse", "data"),
        ),
        setting(
            "warehouse.encrypted",
            &warehouse.encrypted.to_string(),
            origin("warehouse", "encrypted"),
        ),
        setting(
            "files.location",
            &shown(&seen.files(root)),
            origin("files", "location"),
        ),
    ]
}

/// The places of the project at `root` that only their disk protects and whose disk is not
/// encrypted, or cannot be told (MG-REQ-0543.4): the catalog in SQLite, data that is not encrypted
/// and `files`.
fn disks(files: &dyn FileSystem, root: &Path, seen: &Configuration) -> Vec<Setting> {
    disks_to_tell(files, root, seen)
        .into_iter()
        .map(|(key, encrypted)| {
            let said = if encrypted.is_some() { "no" } else { "unknown" };
            let name = format!("disk of {key} encrypted");
            setting(&name, said, text!("runtime-only-the-disk"))
        })
        .collect()
}

/// The setting `name`, whose `value` comes from `origin`.
fn setting(name: &str, value: &str, origin: Text) -> Setting {
    Setting {
        name: name.to_owned(),
        value: value.to_owned(),
        origin,
    }
}

/// Where the value that the environment `name` sees at `key` of `table` comes from: its own section
/// of `project.toml`, that of the project, or the default.
fn declared(name: &str, configuration: &Configuration, (table, key): (&str, &str)) -> Text {
    let project = &configuration.project;
    let file = &project.path;
    let sections = project.value.get("environments");
    let own = sections.and_then(|sections| sections.get(name)?.get(table));
    match own.or_else(|| project.value.get(table)) {
        Some(found) if found.get(key).is_none() => Origin::Default.describe(),
        Some(_) if own.is_some() => text!("runtime-environment-section", name, file),
        Some(_) => text!("runtime-file", file),
        None => Origin::Default.describe(),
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
            Some(code) => Ok(Some(Diagnostic::of_code(code, error.text()))),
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
                detail: error.text(),
            };
            Ok(vec![Diagnostic::of_code(error.code(), error.text())])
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
