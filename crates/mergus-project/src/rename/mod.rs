//! Another name for a table of a project (MG-REQ-0387.4, MG-REQ-0390): the files of its
//! declaration, its section of `mergus.toml` or its table in the file of its connection, and the
//! `inputs` and checks of who reads it. The code of its readers has their local name, so it stays.
//! Nothing is written here: the new text of every file is ready before the first one changes.

mod change;
mod toml_text;
mod yaml_text;

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::{FileSystem, PortError};

use crate::pauta::{Declaration, comparable};
use crate::tables::CHANGES;

use crate::layout::is_reserved;
use crate::{Configuration, Layout, RAW, closest_table, is_table_name};
use change::Change;

/// The end of the name of a declaration.
const DECLARATION: &str = ".model.yaml";

/// The file with the identifiers that tables keep.
const IDS: &str = "code/ids.toml";

/// Everything that another name of a table changes in the files of its project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rename {
    /// The files that change, in the order of their paths.
    pub files: Vec<RenamedFile>,
    /// The lines that change, in the same order.
    pub lines: Vec<RenamedLine>,
    /// The names of the models that read the table, in the order of their files.
    pub readers: Vec<String>,
}

/// A file that changes, in its place, in its name or in both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamedFile {
    /// Its path, relative to the project root, separated by `/`.
    pub path: String,
    /// Its path once the table is renamed.
    pub to: String,
    /// Its text as it was.
    pub before: String,
    /// Its text once the table is renamed.
    pub text: String,
}

/// One line that changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamedLine {
    /// The path of its file, relative to the project root.
    pub path: String,
    /// Its number, from 1.
    pub line: usize,
    /// What it says.
    pub before: String,
    /// What it will say.
    pub after: String,
}

/// Why a table cannot take another name.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RenameError {
    /// The project has no such table.
    Unknown {
        /// The name given.
        name: String,
        /// The closest name there is.
        closest: Option<String>,
    },
    /// No table of its kind can have the new name.
    NotAName {
        /// The name.
        name: String,
        /// Whether it is for a table that a connection loads.
        loaded: bool,
    },
    /// Another table has the new name, or a file its place.
    Taken {
        /// The name.
        name: String,
        /// The path of the file that has it.
        path: String,
    },
    /// The text of a file does not let the name be changed in its place.
    ByHand {
        /// The path of the file.
        path: String,
        /// The line, from 1.
        line: usize,
    },
    /// A file could not be read.
    Port(#[from] PortError),
}

impl Told for RenameError {
    fn text(&self) -> Text {
        match self {
            Self::Unknown { name, closest } => {
                text!("project-rename-unknown", name).suggesting(closest.as_deref())
            }
            Self::NotAName { name, loaded } if *loaded => {
                text!("project-rename-not-loaded-name", name)
            }
            Self::NotAName { name, .. } => text!("project-rename-not-model-name", name),
            Self::Taken { name, path } => text!("project-rename-taken", name, path),
            Self::ByHand { path, line } => text!("project-rename-by-hand", path, line),
            Self::Port(error) => error.text(),
        }
    }
}

displayed!(RenameError);

/// The declarations, the connections and the files of the project that a table is of.
#[derive(Clone, Copy)]
pub struct Renamed<'a> {
    /// The files of the project.
    pub files: &'a dyn FileSystem,
    /// Its folder.
    pub root: &'a Path,
    /// Its models and its declarations.
    pub layout: &'a Layout,
    /// Its configuration.
    pub configuration: &'a Configuration,
}

impl Renamed<'_> {
    /// What changes when the table `from` is called `to`: a model, or one that a connection
    /// loads, with its changes.
    ///
    /// # Errors
    ///
    /// Fails when the project has no table `from`, when `to` is taken or is no name for it, when a file cannot be
    /// read, and when a name is written in a form that is not changed in its place.
    pub fn plan(&self, from: &str, to: &str) -> Result<Rename, RenameError> {
        let loaded = self.configuration.loaded_tables();
        let loaded = loaded.iter().find(|table| same(&table.raw(), from));
        let own = self.model(from).map(|model| model.name.clone());
        let Some(from) = &loaded.map(|table| table.raw()).or(own) else {
            return Err(self.unknown(from));
        };
        if !can_be_called(to, loaded.is_some()) {
            return Err(RenameError::NotAName {
                name: to.to_owned(),
                loaded: loaded.is_some(),
            });
        }
        let mut names = vec![(from.clone(), to.to_owned())];
        if loaded.is_some() {
            names.push((format!("{from}{CHANGES}"), format!("{to}{CHANGES}")));
        }
        let mut change = Change {
            of: self,
            texts: BTreeMap::new(),
        };
        for (from, to) in &names {
            self.free(from, to)?;
            change.declarations(from, to)?;
        }
        match loaded {
            Some(table) => change.connection(table, last(to))?,
            None => change.options(from, to)?,
        }
        let mut found = change.done()?;
        let read = |declaration: &&Declaration| {
            let mut inputs = declaration.inputs.iter();
            inputs.any(|input| names.iter().any(|(from, _)| same(&input.table, from)))
        };
        let readers = self.layout.declarations.iter().filter(read);
        found.readers = readers.map(|reader| reader.name.clone()).collect();
        Ok(found)
    }

    /// The declaration of the table `name`.
    fn declaration(&self, name: &str) -> Option<&Declaration> {
        let mut declarations = self.layout.declarations.iter();
        declarations.find(|own| same(&own.name, name))
    }

    /// The declaration of the model `name`.
    fn model(&self, name: &str) -> Option<&Declaration> {
        self.declaration(name).filter(|own| !own.external)
    }

    /// The error of a table `name` that the project does not have.
    fn unknown(&self, name: &str) -> RenameError {
        let models = self.layout.models.iter().map(|model| model.name.clone());
        let loaded = self.configuration.loaded_tables().into_iter();
        let known: Vec<String> = models.chain(loaded.map(|table| table.raw())).collect();
        RenameError::Unknown {
            name: name.to_owned(),
            closest: closest_table(name, known.iter().map(String::as_str)).map(str::to_owned),
        }
    }

    /// Fails when a table that is not `from` has the name `to`, or when both are written the same.
    fn free(&self, from: &str, to: &str) -> Result<(), RenameError> {
        let taken = |path: &str| RenameError::Taken {
            name: to.to_owned(),
            path: path.to_owned(),
        };
        let own = self.declaration(to);
        if let Some(own) = own.filter(|_| from == to || !same(from, to)) {
            return Err(taken(&own.path));
        }
        let loaded = self.configuration.loaded_tables();
        let mut others = loaded.iter().filter(|table| !table.is_called(from));
        match others.find(|table| table.is_called(to)) {
            Some(table) => Err(taken(&table.path)),
            None => Ok(()),
        }
    }
}

/// Whether a table can have the name `name`: a model, or one that is `loaded` by a connection.
fn can_be_called(name: &str, loaded: bool) -> bool {
    let Some((schema, table)) = name.rsplit_once('.') else {
        return false;
    };
    let valid = name.split('.').all(is_table_name);
    match loaded {
        true => valid && same(schema, RAW) && !comparable(table).ends_with(CHANGES),
        false => valid && !is_reserved(name),
    }
}

/// Whether two names are one.
fn same(one: &str, other: &str) -> bool {
    comparable(one) == comparable(other)
}

/// The last part of the name of a table.
fn last(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(_, table)| table)
}

impl Renamed<'_> {
    /// The path of `name` in `folder`, when no file is there but `old`, the one that takes it: a
    /// file system may take the two names for one.
    fn named(&self, folder: &str, old: &str, name: &str) -> Result<String, RenameError> {
        let path = format!("{folder}/{name}");
        let entries = self.files.list_dir(&self.root.join(folder))?;
        let there = entries
            .iter()
            .filter_map(|entry| entry.file_name()?.to_str());
        let mut others = there.filter(|entry| *entry != old);
        if others.any(|entry| same(entry, name)) {
            return Err(RenameError::Taken {
                name: name.to_owned(),
                path,
            });
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests;
