//! The first draft of a declaration, and what one that exists does not say (MG-REQ-0609): of a model,
//! from its code; of a loaded table, from what its first load gave. Nothing is guessed in silence:
//! what is not known is left out and said.

mod draft;
mod error;
mod known;
mod model;
mod named;
mod told;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_contracts::{Text, text};
use mergus_load::{Attach, KnownTable, Loadable, SqlCatalog, known_tables};
use mergus_ports::{Database, FileSystem, SqlParser};
use mergus_project::{CodeFile, Configuration, Declaration, Fault, RAW, Seed, comparable};

pub use draft::AmendedLine;
pub use error::{Ambiguous, DeclareError, NOT_DRAFTED};
pub use told::{Drafted, DraftedFile};

use draft::Draft;
use known::{SOURCES, Target, declarations};

/// A project whose tables are declared.
pub struct Declaring<'a> {
    /// Its files.
    pub files: &'a dyn FileSystem,
    /// What reads the SQL of its models.
    pub parser: &'a dyn SqlParser,
    /// The database that says the types of their columns, and opens the store.
    pub database: &'a dyn Database,
    /// Its store; `None` when nothing was ever loaded.
    pub store: Option<&'a SqlCatalog>,
    /// Its folder.
    pub root: &'a Path,
    /// The current directory, where a path that is given starts.
    pub current: PathBuf,
    /// Its configuration.
    pub configuration: &'a Configuration,
    /// Its seeds.
    pub seeds: &'a [Seed],
    /// The environment that the command works on.
    pub environment: &'a str,
}

/// The declarations of a project.
struct Declared {
    /// Those with nothing wrong in themselves.
    all: Vec<Declaration>,
    /// What is wrong in the others.
    faults: Vec<Fault>,
}

impl Declaring<'_> {
    /// Drafts the declaration of `given`, a table or a file, or what the one it has does not say.
    /// `chosen` has the table of each name of its code that more than one has. Sources that are read
    /// in place are attached by `attach`. Nothing is written.
    ///
    /// # Errors
    ///
    /// Fails when the project has no such table nor file, when its code breaks a rule, and with
    /// [`DeclareError::Ambiguous`] and [`DeclareError::NotDrafted`] when what is not known has to be
    /// said by a person.
    pub fn drafted(
        &self,
        given: &str,
        chosen: &BTreeMap<String, String>,
        attach: &mut Attach<'_>,
    ) -> Result<Drafted, DeclareError> {
        let declared = declarations(self.files, self.root)?;
        let mut drafted = Drafted::default();
        match self.target(&declared, given)? {
            Target::Loaded(name) => {
                let of_table = BTreeSet::from([name.to_lowercase()]);
                let Some(known) = self.known(&of_table, attach)?.pop() else {
                    let why = text!("upkeep-draft-not-loaded", table = &name);
                    return Err(DeclareError::NotDrafted { table: name, why });
                };
                let (draft, left) = Draft::loaded(&known);
                drafted.left.extend(left);
                drafted.add(self.file_of(&declared, &draft, SOURCES)?);
            }
            Target::Model { name, file } => {
                self.model(&declared, (&name, &file), chosen, attach, &mut drafted)?;
            }
        }
        Ok(drafted)
    }

    /// Writes the declaration of each loaded table that a model reads and that has none, since its
    /// first load is when its columns are known (MG-REQ-0609.4). Returns what was written.
    ///
    /// # Errors
    ///
    /// Fails when the project or its store cannot be read, and when a file cannot be written.
    pub fn loaded(&self, attach: &mut Attach<'_>) -> Result<Drafted, DeclareError> {
        let declared = declarations(self.files, self.root)?;
        let inputs = declared.all.iter().flat_map(|it| &it.inputs);
        let missing = inputs.map(|input| &input.table);
        let missing = missing.filter(|table| is_raw(table) && declared.of(table).is_none());
        let missing: BTreeSet<String> = missing.map(|table| table.to_lowercase()).collect();
        let mut drafted = Drafted::default();
        for known in self.known(&missing, attach)? {
            let (draft, left) = Draft::loaded(&known);
            match self.file_of(&declared, &draft, SOURCES) {
                Ok(file) => drafted.add(file),
                // The file that is there says by itself what is wrong in it.
                Err(DeclareError::Exists { .. } | DeclareError::Invalid(_)) => continue,
                Err(DeclareError::NotDrafted { .. }) => {}
                Err(error) => return Err(error),
            }
            drafted.left.extend(left);
        }
        drafted.write(self.files, self.root)?;
        Ok(drafted)
    }

    /// What is known of the loaded tables `tables`, lowercase names `raw.<table>`.
    fn known(
        &self,
        tables: &BTreeSet<String>,
        attach: &mut Attach<'_>,
    ) -> Result<Vec<KnownTable>, DeclareError> {
        if tables.is_empty() {
            return Ok(Vec::new());
        }
        let project = Loadable {
            root: self.root,
            configuration: self.configuration,
            seeds: self.seeds,
        };
        let place = (self.database, self.store);
        Ok(known_tables(
            place,
            project,
            tables,
            self.environment,
            attach,
        )?)
    }

    /// What writes `draft`: a new file in `folder`, or the lines that its declaration does not say;
    /// and what it leaves out.
    fn file_of(
        &self,
        declared: &Declared,
        draft: &Draft,
        folder: &str,
    ) -> Result<(DraftedFile, Vec<Text>), DeclareError> {
        let not_drafted = |why| DeclareError::NotDrafted {
            table: draft.name.clone(),
            why,
        };
        let (path, before, text, lines, left) = match declared.of(&draft.name) {
            Some(current) => {
                let written = self.text_of(&current.path)?;
                let amended = draft.amended(current, &written).map_err(not_drafted)?;
                let path = current.path.clone();
                (
                    path,
                    Some(written),
                    amended.text,
                    amended.lines,
                    amended.left,
                )
            }
            None => {
                let table = draft.name.rsplit('.').next().unwrap_or(&draft.name);
                let path = format!("{folder}/{table}.model.yaml");
                self.is_free(declared, &path)?;
                if draft.columns.is_empty() {
                    return Err(not_drafted(text!("upkeep-draft-no-columns")));
                }
                let no_key = || text!("upkeep-draft-no-key", table = &draft.name);
                let left = draft.key.is_empty().then(no_key);
                let left = left.into_iter().collect();
                (path, None, draft.text(), Vec::new(), left)
            }
        };
        let file = DraftedFile {
            table: draft.name.clone(),
            path,
            before,
            text,
            lines,
        };
        Ok((file, left))
    }
}

impl Declared {
    /// The declaration of the table `name`, when it has one.
    fn of(&self, name: &str) -> Option<&Declaration> {
        self.all.iter().find(|it| same(&it.name, name))
    }
}

/// Whether the table `name` is one of raw.
fn is_raw(name: &str) -> bool {
    same(name.split('.').next().unwrap_or_default(), RAW)
}

/// Whether two names are one.
fn same(one: &str, other: &str) -> bool {
    comparable(one) == comparable(other)
}

/// The name of the file of `file`, as its declaration writes it.
fn beside(file: &CodeFile) -> &str {
    file.path.rsplit('/').next().unwrap_or(&file.path)
}

#[cfg(test)]
mod tests;
