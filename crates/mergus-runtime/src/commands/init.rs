//! `mergus init`: three questions with defaults, a valid project, three next steps
//! (MG-REQ-1301, MG-REQ-1349); with `--demo`, a project with sample data that a run
//! extracts, transforms, publishes and validates against Menura (MG-REQ-1302).

use mergus_project::ConfigKind;

use crate::commands::args::Invocation;
use crate::commands::error::CliError;
use crate::commands::files::{Entry, Plan, toml_string};
use crate::commands::name::PRODUCT;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::scaffold::valid;
use crate::commands::table::PROFILES;

/// The flag that adds the demo's sample project (MG-REQ-1302).
pub const DEMO: &str = "--demo";

/// The default gold location (MG-REQ-1349.1).
const LOCATION: &str = "gold";

/// The text of `.gitignore` (MG-REQ-1349.2).
const GITIGNORE: &str = ".mergus/\n";

/// The plan of `mergus init` in the current folder: `project.toml`, `models/`, `sources/`
/// and `.gitignore`, and with `--demo` the sample project of [`DEMO_FILES`] and its DuckDB
/// source. Each question whose option is not given is asked when standard input is
/// a terminal and neither `--yes` nor `--json` is given (MG-REQ-1128.4); otherwise its
/// default answers it.
///
/// # Errors
///
/// Fails when the current folder cannot be known, when an answer is not valid, and when
/// `project.toml` or `.gitignore` exists.
pub fn init(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Plan, CliError> {
    let root = ports
        .environment
        .current_dir()
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    let folder = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let asks = !invocation.flag("--yes") && !output.json();
    let input = ports.input.filter(|_| asks);
    let mut answer = |option: &str, question: &str, default: &str| -> Result<String, CliError> {
        if let Some(given) = invocation.value(option) {
            return Ok(given.to_owned());
        }
        let Some(input) = input else {
            return Ok(default.to_owned());
        };
        output.ask(&format!("{question} [{default}]: "))?;
        let typed = input.line().unwrap_or_default();
        let typed = typed.trim();
        Ok(if typed.is_empty() { default } else { typed }.to_owned())
    };
    let name = answer("--name", "Project name", &default_name(&folder))?;
    let profile = answer("--profile", "Storage profile", PROFILES[0])?;
    let location = answer("--location", "Gold location", LOCATION)?;
    valid("project", &name)?;
    if !PROFILES.contains(&profile.as_str()) {
        return Err(CliError::InvalidValue {
            argument: "--profile",
            given: profile,
            closest: PROFILES[0],
        });
    }
    let demo = invocation.flag(DEMO);
    let plan = Plan {
        root,
        entries: entries(&name, &profile, &location, demo),
    };
    plan.check(ports.files)?;
    Ok(plan)
}

/// The entries of a project `name`: `project.toml`, `models/`, `sources/` and `.gitignore`,
/// and with `demo` the demo's zones, sample data and files.
fn entries(name: &str, profile: &str, location: &str, demo: bool) -> Vec<Entry> {
    let mut project = project_toml(name, profile, location);
    if demo {
        project.push_str(&demo_zones(name));
    }
    let mut entries = vec![
        Entry::File("project.toml".to_owned(), project),
        Entry::Folder("models".to_owned()),
        Entry::Folder("sources".to_owned()),
        Entry::File(".gitignore".to_owned(), GITIGNORE.to_owned()),
    ];
    if demo {
        entries.extend(demo_entries());
    }
    entries
}

/// The DuckDB file the demo's source reads, under the project.
const DEMO_DATABASE: &str = "data/shop.duckdb";

/// The sample data: the table `orders` of the demo's source, 1000 rows over 90 days.
const DEMO_DATA: [&str; 2] = [
    "CREATE TABLE orders (id BIGINT NOT NULL, ordered_on DATE NOT NULL, amount DECIMAL(18,2) NOT NULL)",
    "INSERT INTO orders SELECT i, DATE '2026-01-01' + CAST(i % 90 AS INTEGER), \
     CAST((i * 37) % 500 AS DECIMAL(18,2)) / 4 + 1 FROM range(1, 1001) AS t(i)",
];

/// The files of the demo: the source, a transformation, a gold model and the Ossie model
/// over it, named by `ossie/latest` (MG-REQ-0719.4).
const DEMO_FILES: [(&str, &str); 5] = [
    (
        "sources/shop.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"data/shop.duckdb\"\n\n\
         [tables.orders]\nkey = \"id\"\ndeletes = \"none\"\n",
    ),
    (
        "models/stg_orders.sql",
        "SELECT id, ordered_on, amount FROM raw.shop__orders\n",
    ),
    (
        "models/gold/sales/orders.sql",
        "SELECT id, ordered_on, amount FROM stg_orders WHERE amount > 0\n",
    ),
    ("ossie/latest", "shop.yaml\n"),
    ("ossie/shop.yaml", include_str!("demo/shop.yaml")),
];

/// The entries `--demo` adds: the sample data and [`DEMO_FILES`].
fn demo_entries() -> Vec<Entry> {
    let data = Entry::Database(
        DEMO_DATABASE.to_owned(),
        DEMO_DATA.iter().map(|sql| (*sql).to_owned()).collect(),
    );
    std::iter::once(data)
        .chain(
            DEMO_FILES
                .iter()
                .map(|(path, text)| Entry::File((*path).to_owned(), (*text).to_owned())),
        )
        .collect()
}

/// The raw and ops zones of the demo's `project.toml`: local, next to the project folder and
/// not in it, because the raw catalog holds the encryption keys (MG-REQ-1550.3).
fn demo_zones(name: &str) -> String {
    ["raw", "ops"].iter().fold(String::new(), |text, zone| {
        format!(
            "{text}\n[{zone}]\nprofile = \"local\"\nlocation = {}\n",
            toml_string(&format!("../{name}-{zone}")),
        )
    })
}

/// The text of `project.toml`, with its `#:schema` line (MG-REQ-0321, MG-REQ-1349.2).
fn project_toml(name: &str, profile: &str, location: &str) -> String {
    format!(
        "#:schema {}\nname = {}\n\n[gold]\nprofile = {}\nlocation = {}\n",
        ConfigKind::Project.schema_id(),
        toml_string(name),
        toml_string(profile),
        toml_string(location),
    )
}

/// The next steps `init` ends with (MG-REQ-1349.3).
pub fn next_steps() -> String {
    ["new model first_model", "validate", "plan"]
        .iter()
        .fold("Next steps:\n".to_owned(), |text, step| {
            format!("{text}  {PRODUCT} {step}\n")
        })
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
