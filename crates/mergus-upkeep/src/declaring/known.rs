//! What is asked to be drafted: a table, or a file, in a project whatever is wrong in it.

use std::path::Path;

use mergus_contracts::Told;
use mergus_ports::FileSystem;
use mergus_project::{
    CodeFile, DUCKDB, Declaration, Fault, called, closest_table, is_table_name, plain,
    read_declarations,
};

use super::named::tables_called;
use super::{DeclareError, Declared, Declaring, is_raw};
use mergus_contracts::text;

/// The folder of the code of a project, that of its models, and that of its connections.
const CODE: &str = "code";
const MODELS: &str = "code/models";
pub(super) const SOURCES: &str = "code/sources";

/// How the name of a declaration ends.
const DECLARATION: &str = ".model.yaml";

/// What is drafted.
pub(super) enum Target {
    /// A table that a connection loads, `raw.<table>`.
    Loaded(String),
    /// A model, by its name and the file of its code.
    Model { name: String, file: CodeFile },
}

/// The declarations of the project at `root` that can be read, and what is wrong in the others.
pub(super) fn declarations(files: &dyn FileSystem, root: &Path) -> Result<Declared, DeclareError> {
    let read = read_declarations(files, root, CODE, &[MODELS, SOURCES]);
    let (all, faults) = read.map_err(|error| DeclareError::Unreadable(error.text()))?;
    Ok(Declared { all, faults })
}

impl Declaring<'_> {
    /// Every table of the project, declared or loaded.
    pub(super) fn tables(&self, declared: &Declared) -> Vec<String> {
        let mut names: Vec<String> = self.configuration.raw_tables();
        for declaration in &declared.all {
            if called(&declaration.name, names.iter().map(String::as_str)).is_none() {
                names.push(declaration.name.clone());
            }
        }
        names
    }

    /// What `given`, a table or a file, names.
    pub(super) fn target(&self, declared: &Declared, given: &str) -> Result<Target, DeclareError> {
        if let Some(path) = self.path_of(given)? {
            return self.of_file(declared, &path);
        }
        let tables = self.tables(declared);
        let whole = called(given, tables.iter().map(String::as_str)).map(str::to_owned);
        let alone = || {
            let mut same = tables_called(given, "", tables.iter().cloned()).into_iter();
            same.next().filter(|_| same.next().is_none())
        };
        if let Some(name) = whole.or_else(|| (!given.contains('.')).then(alone).flatten()) {
            if is_raw(&name) {
                return Ok(Target::Loaded(name));
            }
            if let Some(declaration) = declared.of(&name) {
                return of_model(declaration);
            }
        }
        for path in code_of(given) {
            if self.exists(&path)? {
                return self.of_file(declared, &path);
            }
        }
        let closest = closest_table(given, tables.iter().map(String::as_str));
        Err(DeclareError::Unknown {
            name: given.to_owned(),
            closest: closest.map(str::to_owned),
        })
    }

    /// The path of the file `given` from the root of the project, when it names one: as the current
    /// directory sees it, or else the root.
    fn path_of(&self, given: &str) -> Result<Option<String>, DeclareError> {
        let is_file = [".sql", ".py", ".yaml"]
            .iter()
            .any(|it| given.ends_with(it));
        if !is_file && !given.contains(['/', '\\']) {
            return Ok(None);
        }
        let root = plain(self.root);
        for folder in [self.current.as_path(), self.root] {
            let path = plain(&folder.join(given));
            let Ok(inside) = path.strip_prefix(&root) else {
                continue;
            };
            let parts = inside.components();
            let parts = parts.map(|part| part.as_os_str().to_string_lossy());
            let shown = parts.collect::<Vec<_>>().join("/");
            if self.exists(&shown)? {
                return Ok(Some(shown));
            }
        }
        Err(DeclareError::NoFile {
            path: given.to_owned(),
        })
    }

    /// What the file at `path` is of: the model whose code it is, the table that it declares, or a
    /// new model.
    fn of_file(&self, declared: &Declared, path: &str) -> Result<Target, DeclareError> {
        let is_of = |it: &&Declaration| {
            it.path == path || it.code.iter().any(|code| code.file.path == path)
        };
        if let Some(declaration) = declared.all.iter().find(is_of) {
            return match declaration.external {
                true => Ok(Target::Loaded(declaration.name.clone())),
                false => of_model(declaration),
            };
        }
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let stem = name.strip_suffix(DECLARATION);
        let stem = stem.or_else(|| name.rsplit_once('.').map(|(stem, _)| stem));
        let stem = stem.unwrap_or(name);
        // A declaration that cannot be read says why before anything is drafted beside it.
        let own = [folder, "/", stem, DECLARATION].concat();
        let faults = declared.faults.iter().filter(|fault| fault.path == own);
        let faults: Vec<Fault> = faults.cloned().collect();
        if !faults.is_empty() {
            return Err(DeclareError::Invalid(faults));
        }
        let name = name_of(folder, stem)?;
        if let Some(taken) = declared.of(&name) {
            let path = taken.path.clone();
            return Err(DeclareError::Taken { name, path });
        }
        let text = self.text_of(path)?;
        let file = CodeFile {
            written: path.rsplit('/').next().unwrap_or(path).to_owned(),
            path: path.to_owned(),
            text,
        };
        Ok(Target::Model { name, file })
    }

    /// The text of the file at `path`.
    pub(super) fn text_of(&self, path: &str) -> Result<String, DeclareError> {
        let read = self.files.read(&self.root.join(path));
        let bytes = read.map_err(|error| DeclareError::Unreadable(error.text()))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Fails when a file is at `path`.
    pub(super) fn is_free(&self, declared: &Declared, path: &str) -> Result<(), DeclareError> {
        if !self.exists(path)? {
            return Ok(());
        }
        let faults = declared.faults.iter().filter(|fault| fault.path == path);
        let faults: Vec<Fault> = faults.cloned().collect();
        match faults.is_empty() {
            true => Err(DeclareError::Exists {
                path: path.to_owned(),
            }),
            false => Err(DeclareError::Invalid(faults)),
        }
    }

    /// Whether a file is at `path`.
    fn exists(&self, path: &str) -> Result<bool, DeclareError> {
        let found = self.files.exists(&self.root.join(path));
        found.map_err(|error| DeclareError::Unreadable(error.text()))
    }
}

/// The model of `declaration`, with its SQL, or else the first file of its code.
fn of_model(declaration: &Declaration) -> Result<Target, DeclareError> {
    let sql = declaration.code_of(DUCKDB);
    let code = sql.or_else(|| declaration.code.first());
    let file = code.map(|code| code.file.clone());
    let name = declaration.name.clone();
    match file {
        Some(file) => Ok(Target::Model { name, file }),
        None => Err(DeclareError::NotDrafted {
            table: name,
            why: text!("upkeep-draft-no-sql"),
        }),
    }
}

/// The paths where the code of a model without a declaration that is called `name` would be.
fn code_of(name: &str) -> Vec<String> {
    let parts: Vec<&str> = name.split('.').collect();
    let folder = match parts.as_slice() {
        ["intermediate", table] => format!("{MODELS}/{table}"),
        ["gold", ..] => format!("{MODELS}/{}", parts.join("/")),
        _ => return Vec::new(),
    };
    [".sql", ".py"].map(|end| format!("{folder}{end}")).into()
}

/// The name of the model whose code is `stem` in `folder`, as `mergus new model` names it: a table of
/// gold under `gold/`, and one of `intermediate` anywhere else.
fn name_of(folder: &str, stem: &str) -> Result<String, DeclareError> {
    let inside = folder.strip_prefix(MODELS).unwrap_or_default();
    let mut parts: Vec<&str> = inside.split('/').filter(|part| !part.is_empty()).collect();
    if parts.first() != Some(&"gold") {
        parts = vec!["intermediate"];
    }
    parts.push(stem);
    match parts.iter().find(|part| !is_table_name(part)) {
        Some(part) => Err(DeclareError::NotAName {
            name: (*part).to_owned(),
        }),
        None => Ok(parts.join(".")),
    }
}

#[cfg(test)]
mod tests {
    use super::{code_of, name_of};

    #[test]
    fn mg_req_0609_a_model_is_named_by_its_file() {
        let name = |folder, stem| name_of(folder, stem).unwrap();
        assert_eq!(name("code/models", "orders"), "intermediate.orders");
        assert_eq!(name("code/models/clean", "orders"), "intermediate.orders");
        assert_eq!(name("code/models/gold", "orders"), "gold.orders");
        assert_eq!(
            name("code/models/gold/sales", "orders"),
            "gold.sales.orders"
        );
        assert!(name_of("code/models", "a b").is_err());
    }

    #[test]
    fn mg_req_0609_the_file_of_a_model_is_found_by_its_name() {
        let first = |name| code_of(name).into_iter().next();
        let path = |name| first(name).unwrap();
        assert_eq!(path("intermediate.orders"), "code/models/orders.sql");
        assert_eq!(
            path("gold.sales.orders"),
            "code/models/gold/sales/orders.sql"
        );
        assert_eq!(first("orders"), None);
        assert_eq!(first("raw.orders"), None);
    }
}
