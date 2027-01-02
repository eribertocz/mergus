//! Walking the project folders into a [`Layout`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_contracts::text;
use mergus_ports::{FileSystem, PortError};

use crate::error::{LayoutError, NameKind, ProjectError};
use crate::names::{is_valid_name, suggest_valid_name};
use crate::pauta::{Declaration, Fault, SUFFIX, comparable, read_declarations, relative};

/// The folder of the files that people write.
const CODE: &str = "code";

/// The folder of the declarations and the code of the models.
const MODELS: &str = "code/models";

/// The folder of the connections and of what is said of the tables they load.
const SOURCES: &str = "code/sources";

/// The schema whose tables are published (MG-REQ-0389.1).
const GOLD: &str = "gold";

/// The schema of the loaded tables, whose declarations are external (MG-REQ-0387.2).
pub const RAW: &str = "raw";

/// The schemas that are not for models: those of Mergus and those that DuckDB and DuckLake keep
/// for themselves (MG-REQ-0387.3).
const RESERVED: [&str; 6] = [
    "mergus",
    RAW,
    "main",
    "temp",
    "pg_catalog",
    "information_schema",
];

/// Whether the table `name` is in a schema that is not for models.
#[must_use]
pub fn is_reserved(name: &str) -> bool {
    let schema = comparable(name.split('.').next().unwrap_or_default());
    RESERVED.contains(&schema.as_str())
}

/// The folders that a project had before its models were written in Pauta, and the text that says
/// what takes the place of each (MG-REQ-0600.3).
const FORMER: [&str; 2] = ["code/functions", "code/macros"];

/// The language of a model file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelLanguage {
    /// A `.sql` file.
    Sql,
    /// A `.py` file.
    Python,
}

impl ModelLanguage {
    /// The engine that computes a model in this language (MG-REQ-0671): `duckdb` or `polars`.
    #[must_use]
    pub fn engine(self) -> &'static str {
        match self {
            Self::Sql => "duckdb",
            Self::Python => "polars",
        }
    }
}

/// One model: a declaration and the code it names (MG-REQ-0600.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// The name of its table, `<schema>.<table>` (MG-REQ-0387).
    pub name: String,
    /// The path of its code, relative to the project root, separated by `/`.
    pub path: String,
    /// The language of its code.
    pub language: ModelLanguage,
    /// What it says of its table.
    pub declaration: Declaration,
}

impl Model {
    /// Whether the table `name` is published: every one of `gold`, and no other (MG-REQ-0389.1).
    #[must_use]
    pub fn is_published(name: &str) -> bool {
        let schema = name.split('.').next().unwrap_or_default();
        name.contains('.') && comparable(schema) == GOLD
    }

    /// The function that is this model, with the table that each of its parameters reads; `None`
    /// for a model that is not of Python.
    #[must_use]
    pub fn python(&self) -> Option<(&str, BTreeMap<String, String>)> {
        if self.language != ModelLanguage::Python {
            return None;
        }
        let code = self.declaration.code_of(crate::pauta::PYTHON)?;
        let inputs = self.declaration.inputs.iter();
        let inputs = inputs.map(|input| (input.local.clone(), input.table.clone()));
        Some((&code.function, inputs.collect()))
    }

    /// The model of `declaration`; `None` when it is of an external table or has no code that
    /// Mergus runs.
    fn of(declaration: &Declaration) -> Option<Self> {
        let sql = declaration.code_of(crate::pauta::DUCKDB);
        let language = match sql {
            Some(_) => ModelLanguage::Sql,
            None => ModelLanguage::Python,
        };
        let code = sql.or_else(|| declaration.code_of(crate::pauta::PYTHON))?;
        Some(Self {
            name: declaration.name.clone(),
            path: code.file.path.clone(),
            language,
            declaration: declaration.clone(),
        })
    }
}

/// The files of a project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The models, in the order of the paths of their declarations.
    pub models: Vec<Model>,
    /// Every declaration, those of external tables included, in the order of their paths.
    pub declarations: Vec<Declaration>,
}

/// Reads the layout of the project at `root` through `files`. A missing `models/`,
/// `sources/` or `seeds/` folder is empty.
///
/// # Errors
///
/// Fails with [`LayoutError::Port`] when the port fails, and with [`LayoutError::Invalid`]
/// carrying every problem found: what the declarations break of Pauta, the names that are not
/// for models, the files of `models/` that no declaration names, the folders of a former form,
/// and the invalid names of `sources/` and `seeds/`.
pub fn read_layout(files: &dyn FileSystem, root: &Path) -> Result<Layout, LayoutError> {
    let (declarations, faults) = read_declarations(files, root, CODE, &[MODELS, SOURCES])?;
    let mut walk = Walk {
        files,
        root,
        problems: Vec::new(),
    };
    walk.places(&declarations);
    walk.unnamed(&declarations, &faults)?;
    walk.problems
        .splice(0..0, faults.into_iter().map(ProjectError::Pauta));
    walk.former()?;
    walk.stems(SOURCES, "toml", NameKind::Source)?;
    walk.stems("code/seeds", "csv", NameKind::Seed)?;
    if walk.problems.is_empty() {
        Ok(Layout {
            models: declarations.iter().filter_map(Model::of).collect(),
            declarations,
        })
    } else {
        Err(LayoutError::Invalid(walk.problems))
    }
}

/// The state of one walk of a project.
struct Walk<'a> {
    files: &'a dyn FileSystem,
    root: &'a Path,
    problems: Vec<ProjectError>,
}

impl Walk<'_> {
    /// Records an error for each of `declarations` whose table is in a schema that is not for it:
    /// a model in one of Mergus, of DuckDB or of the loaded tables, and an external table out of
    /// `raw` (MG-REQ-0387.3).
    fn places(&mut self, declarations: &[Declaration]) {
        for declaration in declarations {
            let first = declaration.name.split('.').next().unwrap_or_default();
            let wrong = if declaration.external {
                comparable(first) != RAW
            } else {
                is_reserved(&declaration.name)
            };
            if wrong {
                self.problems.push(ProjectError::WrongSchema {
                    path: declaration.path.clone(),
                    line: declaration.line_of(&["name"]),
                    name: declaration.name.clone(),
                    schema: first.to_owned(),
                    external: declaration.external,
                });
            }
        }
    }

    /// Records an error for each `.sql` and `.py` file of `models/` that none of `declarations`
    /// names (MG-REQ-0600.2). The code beside a declaration of `faults` is not looked at, because
    /// that one may name it.
    fn unnamed(&mut self, declarations: &[Declaration], faults: &[Fault]) -> Result<(), PortError> {
        let named: BTreeSet<&str> = declarations
            .iter()
            .flat_map(|declaration| declaration.files.iter().map(String::as_str))
            .collect();
        let broken: BTreeSet<&str> = faults
            .iter()
            .filter_map(|fault| fault.path.strip_suffix(SUFFIX))
            .collect();
        for path in self.code(MODELS)? {
            let path = relative(self.root, &path);
            let without = path
                .rsplit_once('.')
                .map_or(path.as_str(), |(stem, _)| stem);
            if !named.contains(path.as_str()) && !broken.contains(without) {
                self.problems.push(undeclared(&path));
            }
        }
        Ok(())
    }

    /// The `.sql` and `.py` files of `folder`, at any depth, in walking order.
    fn code(&self, folder: &str) -> Result<Vec<PathBuf>, PortError> {
        let mut found = Vec::new();
        let start = self.root.join(folder);
        if self.files.exists(&start)? {
            self.code_in(&start, &mut found)?;
        }
        Ok(found)
    }

    /// Adds to `found` the `.sql` and `.py` files of `folder`. An entry is a directory when the
    /// port can list it, and a file otherwise: the port has no other way to tell them apart.
    fn code_in(&self, folder: &Path, found: &mut Vec<PathBuf>) -> Result<(), PortError> {
        for entry in self.files.list_dir(folder)? {
            if self.files.list_dir(&entry).is_ok() {
                self.code_in(&entry, found)?;
            } else if entry
                .extension()
                .is_some_and(|extension| extension == "sql" || extension == "py")
            {
                found.push(entry);
            }
        }
        Ok(())
    }

    /// Records an error for each file of code in a folder of a former form (MG-REQ-0600.3).
    fn former(&mut self) -> Result<(), PortError> {
        for folder in FORMER {
            for path in self.code(folder)? {
                let path = relative(self.root, &path);
                let accepted = text!("project-former-macros");
                self.problems
                    .push(ProjectError::FormerForm { path, accepted });
            }
        }
        Ok(())
    }

    /// Checks the stems of the `*.<extension>` files directly in the folder `folder`.
    fn stems(&mut self, folder: &str, extension: &str, kind: NameKind) -> Result<(), PortError> {
        let folder = self.root.join(folder);
        if !self.files.exists(&folder)? {
            return Ok(());
        }
        for entry in self.files.list_dir(&folder)? {
            if entry.extension().is_some_and(|found| found == extension)
                && self.files.list_dir(&entry).is_err()
            {
                self.check_name(kind, &stem(&entry), &entry);
            }
        }
        Ok(())
    }

    /// Records an error when `name`, carried by `path`, is not valid (MG-REQ-0305).
    fn check_name(&mut self, kind: NameKind, name: &str, path: &Path) {
        if !is_valid_name(name) {
            self.problems.push(ProjectError::InvalidName {
                kind,
                name: name.to_owned(),
                path: relative(self.root, path),
                suggestion: suggest_valid_name(name),
            });
        }
    }
}

/// The error of the code at `path` that no declaration names, with the one it lacks: its name is
/// that of the file, in the schema `gold` or `intermediate` that its folders say.
fn undeclared(path: &str) -> ProjectError {
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let (table, extension) = file.rsplit_once('.').unwrap_or((file, ""));
    let schema = match folder.split_once(&format!("/{GOLD}")) {
        Some((_, below)) if below.is_empty() || below.starts_with('/') => {
            format!("{GOLD}{}", below.replace('/', "."))
        }
        _ => "intermediate".to_owned(),
    };
    let engine = match extension {
        "py" => crate::pauta::PYTHON,
        _ => crate::pauta::DUCKDB,
    };
    ProjectError::Undeclared {
        path: path.to_owned(),
        declaration: format!("{folder}/{table}{SUFFIX}"),
        lines: format!(
            "pauta: 1\nname: {schema}.{table}\ncode: {{{engine}: {file}}}\ncolumns:\n  id: int64"
        ),
    }
}

/// Returns the stem of `path` as text.
fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
