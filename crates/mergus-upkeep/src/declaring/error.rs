//! Why a declaration is not drafted.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_load::InputError;
use mergus_ports::PortError;
use mergus_project::Fault;

/// The code of what only a person can say.
pub const NOT_DRAFTED: &str = "MG-0664";

/// Why a declaration is not drafted. Nothing was written.
#[derive(Debug, thiserror::Error)]
pub enum DeclareError {
    /// The project has no table with the name given.
    Unknown {
        /// The name.
        name: String,
        /// The closest name there is.
        closest: Option<String>,
    },
    /// The project has no file at the path given.
    NoFile {
        /// The path.
        path: String,
    },
    /// The name of a file cannot be that of a table.
    NotAName {
        /// The name.
        name: String,
    },
    /// Another declaration has the name of the model of a file.
    Taken {
        /// The name.
        name: String,
        /// The path of the declaration.
        path: String,
    },
    /// A file is where a new declaration goes.
    Exists {
        /// Its path.
        path: String,
    },
    /// The code or a declaration breaks rules of Pauta.
    Invalid(Vec<Fault>),
    /// A name of the code is that of more than one table.
    Ambiguous(Ambiguous),
    /// It needs something that is not known.
    NotDrafted {
        /// The table.
        table: String,
        /// What is not known.
        why: Text,
    },
    /// A file cannot be written.
    Unwritable {
        /// Its path.
        path: String,
        /// Why.
        why: Text,
    },
    /// A file of the project cannot be read.
    Unreadable(Text),
    /// The store or a source cannot be read.
    Load(#[from] InputError),
    /// The database failed.
    Port(#[from] PortError),
}

/// A name of the code of a model that more than one table has (MG-REQ-0609.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ambiguous {
    /// The model.
    pub model: String,
    /// The name.
    pub name: String,
    /// The tables that have it, in order.
    pub tables: Vec<String>,
}

impl Ambiguous {
    /// The tables, as a text lists them.
    #[must_use]
    pub fn list(&self) -> String {
        let tables = self.tables.iter().map(|it| format!("`{it}`"));
        tables.collect::<Vec<_>>().join(", ")
    }
}

impl Told for DeclareError {
    fn text(&self) -> Text {
        match self {
            Self::Unknown { name, closest } => {
                text!("upkeep-draft-unknown", name).suggesting(closest.as_deref())
            }
            Self::NoFile { path } => text!("upkeep-draft-no-file", path),
            Self::NotAName { name } => text!("upkeep-draft-not-a-name", name),
            Self::Taken { name, path } => text!("upkeep-draft-taken", name, path),
            Self::Exists { path } => text!("upkeep-draft-exists", path),
            Self::Invalid(faults) => faults.first().map_or_else(
                || text!("upkeep-draft-no-sql"),
                |fault| fault.detail.clone(),
            ),
            Self::Ambiguous(found) => {
                let why = text!(
                    "upkeep-draft-many",
                    name = &found.name,
                    tables = found.list()
                );
                text!("upkeep-not-drafted", table = &found.model, why)
            }
            Self::NotDrafted { table, why } => text!("upkeep-not-drafted", table, why),
            Self::Unwritable { path, why } => text!("upkeep-draft-unwritable", path, why),
            Self::Unreadable(why) => why.clone(),
            Self::Load(error) => error.text(),
            Self::Port(error) => error.text(),
        }
    }
}

displayed!(DeclareError);
