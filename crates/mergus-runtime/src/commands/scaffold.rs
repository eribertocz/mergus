//! `mergus new model` and `mergus add source`: a minimal example, in the
//! project found from the current directory (MG-REQ-1304, MG-REQ-1350).

use mergus_contracts::Told;
use mergus_project::{
    ConfigKind, SecretForm, comparable, is_table_name, is_valid_name, new_model_files,
    read_declarations, suggest_table_name, suggest_valid_name,
};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::files::{Entry, Plan};
use crate::commands::ports::Ports;
use crate::commands::project;

/// The plan of `mergus new model`: the declaration `code/models/<name>.model.yaml` of the table
/// `intermediate.<name>` and its SQL beside it, or a Python file with `--py`. With `--gold` they
/// are under `code/models/gold/<schema>/` and the table is `gold.<schema>.<name>`.
///
/// # Errors
///
/// Fails when no project is found, when the name or the schema is not valid, when a file
/// exists or another model has the name.
pub(crate) fn new_model(ports: &Ports<'_>, invocation: &Invocation) -> Result<Plan, CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let table = valid_table("model", invocation.value("name").unwrap_or_default())?;
    let (folder, name) = match invocation.value("--gold") {
        Some(schema) => {
            let schema = valid_table("schema", schema)?;
            let folder = format!("{MODELS}/gold/{schema}");
            (folder, format!("gold.{schema}.{table}"))
        }
        None => (MODELS.to_owned(), format!("intermediate.{table}")),
    };
    let files = new_model_files(&folder, &name, invocation.flag("--py"));
    let entries = files.map(|(path, text)| Entry::File(path, text)).into();
    let plan = Plan { entries, root };
    plan.check(ports.files)?;
    let found = read_declarations(ports.files, &plan.root, CODE, &[MODELS]);
    let (declarations, _) = found.map_err(|error| CommandError::Unreadable(error.text()))?;
    let mut declarations = declarations.into_iter();
    match declarations.find(|own| comparable(&own.name) == comparable(&name)) {
        Some(taken) => Err(CommandError::NameTaken {
            name,
            path: taken.path,
        }),
        None => Ok(plan),
    }
}

/// The folder of the code of a project, and that of its models.
const CODE: &str = "code";
const MODELS: &str = "code/models";

/// Returns `name` when a table can have it (MG-REQ-0608).
///
/// # Errors
///
/// Fails with [`CommandError::InvalidName`], suggesting a valid name.
fn valid_table<'a>(kind: &'static str, name: &'a str) -> Result<&'a str, CommandError> {
    if is_table_name(name) {
        return Ok(name);
    }
    Err(CommandError::InvalidName {
        kind,
        name: name.to_owned(),
        suggestion: suggest_table_name(name),
    })
}

/// The plan of `mergus add source`: `code/sources/<name>.toml`, its connection a secret reference.
///
/// # Errors
///
/// Fails when no project is found, when the name is not valid or the file exists.
pub(crate) fn add_source(ports: &Ports<'_>, invocation: &Invocation) -> Result<Plan, CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let name = valid("source", invocation.value("name").unwrap_or_default())?;
    let text = format!(
        "#:schema {}\nkind = \"database\"\nengine = \"postgresql\"\nconnection = {}\n",
        ConfigKind::Source.schema_id(),
        SecretForm::Name(name.to_owned()).text()
    );
    let plan = Plan {
        entries: vec![Entry::File(format!("code/sources/{name}.toml"), text)],
        root,
    };
    plan.check(ports.files)?;
    Ok(plan)
}

/// Returns `name` when it is a valid name of `kind` (MG-REQ-0305).
///
/// # Errors
///
/// Fails with [`CommandError::InvalidName`], suggesting a valid name.
pub(crate) fn valid<'a>(kind: &'static str, name: &'a str) -> Result<&'a str, CommandError> {
    if is_valid_name(name) {
        Ok(name)
    } else {
        Err(CommandError::InvalidName {
            kind,
            name: name.to_owned(),
            suggestion: suggest_valid_name(name),
        })
    }
}
