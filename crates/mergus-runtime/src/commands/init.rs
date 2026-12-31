//! `mergus init`: four questions with defaults, a valid project, three next steps
//! (MG-REQ-1301, MG-REQ-1349); with `--demo`, a project with sample data that a run
//! extracts, transforms, publishes and validates against Menura (MG-REQ-1302).

use std::path::Path;

use mergus_contracts::{Text, text};
use mergus_ports::{SqlText, sql};
use mergus_project::{ConfigKind, SecretForm, plain};
use serde_json::json;

use crate::Asked;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::files::{Entry, Plan, toml_string};
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::scaffold::valid;
use crate::commands::table::{BOOLEANS, CATALOG_SECRET, DATA_PLACE, DEMO, ENCRYPTED, FILES_PLACE};
use mergus_command::UsageError;

/// The answer that keeps the catalog in SQLite (MG-REQ-0532.1).
const SQLITE: &str = "sqlite";

/// The place of the data that `init` proposes (MG-REQ-0538.5).
const DATA: &str = "warehouse/data";

/// The plan of `mergus init` in the current folder: `project.toml`, `models/` and `sources/` in
/// `code/`, and with `--demo` the sample project of [`DEMO_FILES`] and its DuckDB source. Each
/// question whose option is not given is asked when standard input is
/// a terminal and neither `--yes` nor `--json` is given (MG-REQ-1128.4); otherwise its
/// default answers it.
///
/// # Errors
///
/// Fails when the current folder cannot be known, when an answer is not valid, and when
/// `project.toml` exists.
pub(crate) fn init(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Plan, CommandError> {
    let root = ports
        .environment
        .current_dir()
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    let folder = root.file_name().unwrap_or_default().to_string_lossy();
    let asks = !invocation.flag("--yes") && !output.json();
    let person = ports.who_answers(Asked::Choice).filter(|_| asks);
    let mut answer =
        |option: &str, question: Text, default: &str| -> Result<String, CommandError> {
            if let Some(given) = invocation.value(option) {
                return Ok(given.to_owned());
            }
            let Some(person) = person else {
                return Ok(default.to_owned());
            };
            output.ask(&text!("runtime-choice", question, default))?;
            let typed = person.answer(Asked::Choice, &ports.cancel).text();
            let typed = typed.trim();
            Ok(if typed.is_empty() { default } else { typed }.to_owned())
        };
    let proposed = default_name(&folder);
    let name = answer("--name", text!("runtime-project-name"), &proposed)?;
    valid("project", &name)?;
    let catalog = answer(CATALOG_SECRET, text!("runtime-catalog-kind"), SQLITE)?;
    let secret = secret_of(&catalog)?;
    let data = answer(DATA_PLACE, text!("runtime-data-place"), DATA)?;
    // MG-REQ-0543.1: together on this computer, the disk protects both.
    let together = secret.is_none() && plain(&root.join(&data)).starts_with(&root);
    let proposed = BOOLEANS[usize::from(together)];
    let encrypted = answer(ENCRYPTED, text!("runtime-encrypt-data"), proposed)?;
    if !BOOLEANS.contains(&encrypted.as_str()) {
        return Err(wrong(ENCRYPTED, &encrypted, proposed));
    }
    say_who_reads(ports, &root, output)?;
    let places = Places {
        secret,
        data,
        encrypted,
        files: invocation.value(FILES_PLACE).map(str::to_owned),
    };
    let entries = entries(&project_toml(&name, &places), invocation.flag(DEMO));
    let plan = Plan { root, entries };
    plan.check(ports.files)?;
    Ok(plan)
}

/// Says who can read the store, where it is chosen (MG-REQ-0532.6, MG-REQ-0543.2), and that the
/// disk of `root` is not known to be encrypted, which blocks nothing (MG-REQ-0543.4).
fn say_who_reads(
    ports: &Ports<'_>,
    root: &Path,
    output: &mut Output<'_>,
) -> Result<(), CommandError> {
    output.progress(&text!("runtime-who-reads-the-store"))?;
    if ports.files.disk(root).encrypted != Some(true) {
        output.progress(&text!("runtime-disk-not-encrypted"))?;
    }
    Ok(())
}

/// The error of the answer `given` to `argument`, with a valid one.
fn wrong(argument: &'static str, given: &str, closest: &'static str) -> CommandError {
    let given = given.to_owned();
    let error = UsageError::InvalidValue {
        argument,
        given,
        closest,
    };
    error.into()
}

/// The answers that say where the parts of a project are, and whether its data is encrypted.
struct Places {
    /// The secret of the PostgreSQL connection; `None` for SQLite.
    secret: Option<String>,
    data: String,
    encrypted: String,
    files: Option<String>,
}

/// The secret that `catalog` answers, `None` for SQLite.
fn secret_of(catalog: &str) -> Result<Option<String>, CommandError> {
    if catalog == SQLITE {
        return Ok(None);
    }
    if SecretForm::of_value(&json!({ "secret": catalog })).is_none() {
        return Err(UsageError::NotASecretName {
            argument: CATALOG_SECRET,
        }
        .into());
    }
    Ok(Some(catalog.to_owned()))
}

/// The entries of a project whose `project.toml` is `project`: that file, `models/` and
/// `sources/`, and with `demo` the demo's sample data and files.
fn entries(project: &str, demo: bool) -> Vec<Entry> {
    let mut entries = vec![
        Entry::File("code/project.toml".to_owned(), project.to_owned()),
        Entry::Folder("code/models".to_owned()),
        Entry::Folder("code/sources".to_owned()),
    ];
    if demo {
        entries.extend(demo_entries());
    }
    entries
}

/// The DuckDB file the demo's source reads, under the project.
const DEMO_DATABASE: &str = "files/shop.duckdb";

/// The sample data: the table `orders` of the demo's source, 1000 rows over 90 days.
const DEMO_DATA: [SqlText; 2] = [
    sql!(
        "CREATE TABLE orders (id BIGINT NOT NULL, ordered_on DATE NOT NULL, amount DECIMAL(18,2) NOT NULL)"
    ),
    sql!(
        "INSERT INTO orders SELECT i, DATE '2026-01-01' + CAST(i % 90 AS INTEGER), \
     CAST((i * 37) % 500 AS DECIMAL(18,2)) / 4 + 1 FROM range(1, 1001) AS t(i)"
    ),
];

/// The files of the demo: the source, a transformation, a gold model and the Ossie model
/// over it, named by `code/ossie/latest` (MG-REQ-0719.4).
const DEMO_FILES: [(&str, &str); 8] = [
    (
        "code/sources/shop.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"files/shop.duckdb\"\n\n\
         [tables.orders]\nkey = \"id\"\ndeletes = \"none\"\n",
    ),
    (
        "code/sources/orders.model.yaml",
        include_str!("demo/sources/orders.model.yaml"),
    ),
    (
        "code/models/intermediate/orders.model.yaml",
        include_str!("demo/models/intermediate/orders.model.yaml"),
    ),
    (
        "code/models/intermediate/orders.sql",
        "SELECT id, ordered_on, amount FROM orders WHERE amount > 0\n",
    ),
    (
        "code/models/gold/sales/orders.model.yaml",
        include_str!("demo/models/gold/sales/orders.model.yaml"),
    ),
    (
        "code/models/gold/sales/orders.sql",
        "SELECT id, ordered_on, amount FROM orders\n",
    ),
    ("code/ossie/latest", "shop.yaml\n"),
    ("code/ossie/shop.yaml", include_str!("demo/shop.yaml")),
];

/// The entries `--demo` adds: the sample data and [`DEMO_FILES`].
fn demo_entries() -> Vec<Entry> {
    let data = Entry::Database(DEMO_DATABASE.to_owned(), DEMO_DATA.to_vec());
    std::iter::once(data)
        .chain(
            DEMO_FILES
                .iter()
                .map(|(path, text)| Entry::File((*path).to_owned(), (*text).to_owned())),
        )
        .collect()
}

/// The text of `project.toml`, with its `#:schema` line (MG-REQ-0321, MG-REQ-1349.2): the name,
/// whether the data is encrypted, and what differs from the default (MG-REQ-0538.5). With
/// PostgreSQL the place of the data is always written.
fn project_toml(name: &str, places: &Places) -> String {
    let mut text = format!(
        "#:schema {}\nname = {}\n\n[warehouse]\n",
        ConfigKind::Project.schema_id(),
        toml_string(name),
    );
    if let Some(secret) = &places.secret {
        text.push_str(&format!(
            "catalog = {{ secret = {} }}\n",
            toml_string(secret)
        ));
    }
    if places.secret.is_some() || places.data != DATA {
        text.push_str(&format!("data = {}\n", toml_string(&places.data)));
    }
    text.push_str(&format!("encrypted = {}\n", places.encrypted));
    if let Some(files) = &places.files {
        text.push_str(&format!("\n[files]\nlocation = {}\n", toml_string(files)));
    }
    text
}

/// The default project name: the folder name, lowercased, every character outside
/// `[a-z0-9_]` turned into `_` (MG-REQ-1349.1).
fn default_name(folder: &str) -> String {
    folder
        .to_lowercase()
        .chars()
        .map(|character| match character {
            'a'..='z' | '0'..='9' | '_' => character,
            _ => '_',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::default_name;

    #[test]
    fn default_names_are_lowercase_identifiers_of_the_folder() {
        assert_eq!(default_name("My Sales-2"), "my_sales_2");
        assert_eq!(default_name("Café"), "caf_");
    }
}
