//! The effective options of each model: when and how it runs, from the folder `mergus.toml` files
//! (MG-REQ-0332, MG-REQ-0391), and what its declaration says of its table, with the origin of
//! every value (MG-REQ-0367).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ports::FileSystem;
use serde_json::{Map, Value, json};

use super::convert::Segment;
use super::folder::{ALL, FolderFile, parent, read_folders};
use crate::pauta::comparable;
use crate::{Declaration, Layout, LayoutError, Model};

/// Where the effective value of an option comes from (MG-REQ-0367).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    /// A declaration or a folder `mergus.toml`.
    File {
        /// The path of the file, relative to the project root, separated by `/`.
        path: String,
        /// The line of the key, from 1.
        line: usize,
    },
    /// The default of the option.
    Default,
}

/// One value and its origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// The value, as JSON; `null` for an option that has no value.
    pub value: Value,
    /// Where it comes from.
    pub origin: Origin,
}

/// The effective value of one option.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effective {
    /// An option taken whole from the most specific level that sets it.
    Single(Setting),
    /// A list option, `checks`, `warnings` or `tags`, with one origin per item. An item of
    /// `checks` or `warnings` is the table of that test alone, such as
    /// `{ "row_count_change": 20 }` (MG-REQ-0806.5).
    List(Vec<Setting>),
}

/// The effective options of one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelOptions {
    /// The model name.
    pub name: String,
    /// The path of its code, relative to the project root.
    pub path: String,
    /// Every option, by name; `warnings` only when some level sets a test in it.
    pub options: BTreeMap<String, Effective>,
}

impl ModelOptions {
    /// Whether the table of the model is published: every one of `gold` (MG-REQ-0389.1).
    #[must_use]
    pub fn is_published(&self) -> bool {
        Model::is_published(&self.name)
    }
}

/// The option with the tests that publish with a warning (MG-REQ-0808).
pub(super) const WARNINGS: &str = "warnings";

/// The options of a folder `mergus.toml` besides `warnings`, each with its default: when and how
/// a model runs, and never which table comes out, so none is in a fingerprint (MG-REQ-0391.3).
const WHEN_AND_HOW: [(&str, Value); 8] = [
    ("every", Value::Null),
    ("fresh", Value::Null),
    ("inherit", Value::Bool(true)),
    ("memory", Value::Null),
    ("order_by", Value::Null),
    ("partitioned_by", Value::Null),
    ("run_alone", Value::Bool(false)),
    ("wall_time", Value::Null),
];

/// Whether the option `name` says when and how a model runs, and not which table comes out: it
/// is in no fingerprint (MG-REQ-0391.3).
#[must_use]
pub fn is_when_or_how(name: &str) -> bool {
    name == WARNINGS || WHEN_AND_HOW.iter().any(|(option, _)| *option == name)
}

/// Reads the folder `mergus.toml` files of the project at `root` and returns the effective
/// options of every model of `layout`, in its order.
///
/// # Errors
///
/// Fails with [`LayoutError::Port`] when a file cannot be read, [`LayoutError::Schema`] when
/// the bundled folder schema is broken, and [`LayoutError::Invalid`] with every problem
/// found, file by file in walking order, each file's problems ordered by line, code and key.
pub fn read_model_options(
    files: &dyn FileSystem,
    root: &Path,
    layout: &Layout,
) -> Result<Vec<ModelOptions>, LayoutError> {
    let mut problems = Vec::new();
    let folders = read_folders(files, root, layout, &mut problems)?;
    if !problems.is_empty() {
        return Err(LayoutError::Invalid(problems));
    }
    let sections = sections(&folders);
    Ok(layout
        .models
        .iter()
        .map(|model| resolve(model, &sections))
        .collect())
}

/// The tables of the folder files of a project.
type Sections<'a> = BTreeMap<(&'a str, String), Level<'a>>;

/// One table of a folder file that may set options of a model.
#[derive(Clone, Copy)]
struct Level<'a> {
    file: &'a FolderFile,
    section: &'a str,
    table: &'a Map<String, Value>,
}

impl Level<'_> {
    /// The origin of `option` at this level: the file and the line of its key.
    fn origin(&self, option: &str) -> Origin {
        let at = [
            Segment::Key(self.section.to_owned()),
            Segment::Key(option.to_owned()),
        ];
        Origin::File {
            path: self.file.path.clone(),
            line: self
                .file
                .converted
                .lines
                .get(&at[..])
                .map_or(1, |lines| lines.key),
        }
    }
}

impl Level<'_> {
    /// Each test of `tests`, the table `warnings` of this level: a table of that test alone, at the
    /// line that writes it. `freshness` holds one for each column.
    fn tests(&self, tests: &Map<String, Value>) -> Vec<Setting> {
        let mut found = Vec::new();
        for (test, value) in tests {
            match value {
                Value::Object(columns) => {
                    for (column, value) in columns {
                        let one = json!({ test: { column: value } });
                        found.push(self.test(&[test, column], one));
                    }
                }
                value => found.push(self.test(&[test], json!({ test: value }))),
            }
        }
        found
    }

    /// The test `value`, written at the keys `at` of the table `warnings`.
    fn test(&self, at: &[&str], value: Value) -> Setting {
        let path: Vec<Segment> = [self.section, WARNINGS]
            .iter()
            .chain(at)
            .map(|key| Segment::Key((*key).to_owned()))
            .collect();
        let line = self.file.converted.lines.get(&path);
        Setting {
            value,
            origin: Origin::File {
                path: self.file.path.clone(),
                line: line.map_or(1, |lines| lines.key),
            },
        }
    }
}

/// The effective options of `model`.
fn resolve(model: &Model, sections: &Sections<'_>) -> ModelOptions {
    let levels = levels(model, sections);
    let mut options = declared(&model.declaration);
    for (option, default) in WHEN_AND_HOW {
        let first = levels.iter().find_map(|level| {
            let value = level.table.get(option)?.clone();
            let origin = level.origin(option);
            Some(Setting { value, origin })
        });
        let setting = first.unwrap_or(Setting {
            value: default,
            origin: Origin::Default,
        });
        options.insert(option.to_owned(), Effective::Single(setting));
    }
    // Of the levels that set tests, only the most specific one counts (MG-REQ-0332).
    let warnings = levels.iter().find_map(|level| {
        let tests = level.table.get(WARNINGS)?.as_object()?;
        Some(level.tests(tests))
    });
    if let Some(warnings) = warnings.filter(|warnings| !warnings.is_empty()) {
        options.insert(WARNINGS.to_owned(), Effective::List(warnings));
    }
    ModelOptions {
        name: model.name.clone(),
        path: model.path.clone(),
        options,
    }
}

/// What `declaration` says of its table, as options, each at its line: what identifies a row and
/// what is never empty as the tests that hold them, what is about a person as its decision, and
/// who answers for it.
fn declared(declaration: &Declaration) -> BTreeMap<String, Effective> {
    let at = |line: usize| Origin::File {
        path: declaration.path.clone(),
        line,
    };
    let setting = |field: &str, value: Value| {
        let written = (!value.is_null()).then(|| at(declaration.line_of(&[field])));
        let origin = written.unwrap_or(Origin::Default);
        Setting { value, origin }
    };
    let single = |field: &str, value: Value| Effective::Single(setting(field, value));
    let text = |field: &str, value: &Option<String>| single(field, json!(value));
    let key = declaration.key.as_ref();
    let shown_key = key.map_or(Value::Null, |key| json!(key));
    let mut checks: Vec<Setting> = key
        .map(|key| match key.as_slice() {
            [] => json!({ "one_row": true }),
            key => json!({ "unique": key }),
        })
        .map(|test| setting("key", test))
        .into_iter()
        .collect();
    for column in &declaration.columns {
        let named = |name: &String| comparable(name) == comparable(&column.name);
        if column.required || key.is_some_and(|key| key.iter().any(named)) {
            // `[` begins a set in the patterns of the test, and is a letter like any other here.
            let pattern = column.name.replace('[', "\\[");
            checks.push(Setting {
                value: json!({ "not_null": pattern }),
                origin: at(column.line),
            });
        }
    }
    let tags = declaration
        .tags
        .iter()
        .map(|tag| setting("tags", json!(tag)));
    BTreeMap::from([
        ("checks".to_owned(), Effective::List(checks)),
        (
            "description".to_owned(),
            text("description", &declaration.description),
        ),
        ("key".to_owned(), single("key", shown_key)),
        ("owner".to_owned(), text("owner", &declaration.owner)),
        ("pii".to_owned(), single("columns", personal(declaration))),
        ("tags".to_owned(), Effective::List(tags.collect())),
    ])
}

/// The decision about each column of which `declaration` says whether it is about a person.
fn personal(declaration: &Declaration) -> Value {
    let columns = declaration.columns.iter();
    let decisions: Map<String, Value> = columns
        .filter_map(|column| {
            let personal = column.personal_data?;
            let decision = if personal { "allow" } else { "none" };
            let reason = format!("personal_data: {personal}");
            let decision = json!({ decision: true, "reason": reason });
            Some((column.name.clone(), decision))
        })
        .collect();
    match decisions.is_empty() {
        true => Value::Null,
        false => Value::Object(decisions),
    }
}

/// The levels of `model`, most specific first (MG-REQ-0332): its section, `[all]` of its
/// folder, then `[all]` of each parent folder, nearest first, unless the section says
/// `inherit = false` (MG-REQ-0334).
fn levels<'a>(model: &'a Model, sections: &Sections<'a>) -> Vec<Level<'a>> {
    let own = parent(&model.declaration.path);
    let level = |folder: &'a str, section: &str| sections.get(&(folder, comparable(section)));
    let mut levels: Vec<Level<'a>> = Vec::new();
    let mut inherit = true;
    if let Some(level) = level(own, model.declaration.table()) {
        inherit = level.table.get("inherit") != Some(&Value::Bool(false));
        levels.push(*level);
    }
    let mut folder = own;
    loop {
        levels.extend(level(folder, ALL));
        if !inherit || folder == "code/models" || folder.is_empty() {
            break;
        }
        folder = parent(folder);
    }
    levels
}

/// Each table of the files `folders`, by its folder and its name as names are compared.
fn sections(folders: &[FolderFile]) -> Sections<'_> {
    let tables = folders.iter().flat_map(|file| {
        let sections = file.converted.value.as_object().into_iter().flatten();
        sections.filter_map(|(section, value)| {
            let table = value.as_object()?;
            let level = Level {
                file,
                section,
                table,
            };
            Some(((file.folder.as_str(), comparable(section)), level))
        })
    });
    tables.collect()
}
