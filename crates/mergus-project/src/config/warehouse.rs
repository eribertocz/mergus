//! Where the store of a project is (MG-REQ-0532, MG-REQ-0538): the folder of `[warehouse]`,
//! its catalog, its data, whether it is encrypted, and `published/`, where who reads gold
//! finds it.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::Configuration;

/// The table of the store, in `project.toml` and in an environment.
pub(super) const WAREHOUSE: &str = "warehouse";

/// The kind of catalog in files of this computer, the default (MG-REQ-0532.1).
const SQLITE: &str = "sqlite";

/// The catalog file of a store in SQLite.
const CATALOG_FILE: &str = "catalog.sqlite";

/// The folder of the data files, in the folder of the store.
const DATA: &str = "data";

/// The folder of the published documents (MG-REQ-0245.1).
const PUBLISHED: &str = "published";

/// The folder of the project that holds its code (MG-REQ-0538).
pub const CODE: &str = "code";

/// The folder of the project that is of Mergus alone (MG-REQ-0538).
pub const MERGUS: &str = "mergus";

/// The folder of the project that holds what is no table (MG-REQ-0538).
const FILES: &str = "files";

/// The catalog of a store, which is also the kind of its operations (MG-REQ-0532).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Catalog {
    /// A SQLite file of this computer.
    Sqlite {
        /// The file.
        file: PathBuf,
    },
    /// The schema `warehouse` of a PostgreSQL database.
    Postgres {
        /// The reference of its connection, `{ secret = "<name>" }`.
        secret: String,
    },
}

impl Catalog {
    /// The name errors give the catalog by: its file, or the reference of its secret, never
    /// the value of the secret.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Sqlite { file } => file.display().to_string(),
            Self::Postgres { secret } => secret.clone(),
        }
    }
}

/// The store of a project, as one environment sees it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Warehouse {
    /// The folder of the store.
    pub location: PathBuf,
    /// Its catalog.
    pub catalog: Catalog,
    /// The folder of its data files.
    pub data: PathBuf,
    /// The folder of the published documents (MG-REQ-0538.4).
    pub published: PathBuf,
    /// Whether its data files are encrypted (MG-REQ-0543).
    pub encrypted: bool,
}

impl Warehouse {
    /// Whether its data is in an object store, such as `s3://company/sales`.
    #[must_use]
    pub fn in_object_store(&self) -> bool {
        self.data.to_str().is_some_and(|data| data.contains("://"))
    }

    /// The store in the folder `location`, with the keys of `table`, whose relative paths start
    /// at `root`; its documents are in `published` unless `table` names the place of the data.
    fn of(table: Option<&Value>, root: &Path, location: PathBuf, published: PathBuf) -> Self {
        let text = |key: &str| table?.get(key)?.as_str();
        let named = text("data").map(|data| {
            if data.contains("://") {
                PathBuf::from(data)
            } else {
                plain(&root.join(data))
            }
        });
        Self {
            catalog: match text("catalog") {
                Some(secret) if secret != SQLITE => Catalog::Postgres {
                    secret: secret.to_owned(),
                },
                _ => Catalog::Sqlite {
                    file: location.join(CATALOG_FILE),
                },
            },
            published: match &named {
                Some(data) if *data != location.join(DATA) => data.join(PUBLISHED),
                _ => published,
            },
            data: named.unwrap_or_else(|| location.join(DATA)),
            encrypted: table
                .and_then(|table| table.get("encrypted")?.as_bool())
                .unwrap_or(false),
            location,
        }
    }
}

/// `path` without its `.` and `..` parts.
#[must_use]
pub fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain
}

impl Configuration {
    /// The store of the project at `root`, as the environment of this configuration sees it.
    #[must_use]
    pub fn warehouse(&self, root: &Path) -> Warehouse {
        let table = self.warehouse_table();
        if let Some(own) = &self.own_store {
            let encrypted = table.and_then(|table| table.get("encrypted")).cloned();
            let table = encrypted.map(|encrypted| serde_json::json!({ "encrypted": encrypted }));
            return Warehouse::of(table.as_ref(), root, plain(own), plain(own).join(PUBLISHED));
        }
        let location = table
            .and_then(|table| table.get("location")?.as_str())
            .unwrap_or(WAREHOUSE);
        let published = plain(root).join(MERGUS).join(PUBLISHED);
        Warehouse::of(table, root, plain(&root.join(location)), published)
    }

    /// The folder of what is no table, of the project at `root` (MG-REQ-0538.5).
    #[must_use]
    pub fn files(&self, root: &Path) -> PathBuf {
        let location = self
            .project
            .value
            .get(FILES)
            .and_then(|files| files.get("location")?.as_str());
        plain(&root.join(location.unwrap_or(FILES)))
    }

    /// The name of the project.
    #[must_use]
    pub fn name(&self) -> &str {
        self.project
            .value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}
