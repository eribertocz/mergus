//! The DuckLake catalogs a connection of the `Database` port attaches.

use std::fmt;

use crate::{SqlText, quote_qualified};

/// A DuckLake catalog to attach to a connection. Its `Debug` hides `metadata`, which holds
/// the resolved connection of a PostgreSQL catalog (MG-REQ-1002).
#[derive(Clone, PartialEq, Eq)]
pub struct DuckLakeCatalog {
    /// The name the catalog is attached as.
    pub alias: String,
    /// The metadata database of the catalog, such as a DuckDB file.
    pub metadata: String,
    /// The directory or object-store prefix of the catalog's data files.
    pub data_path: String,
    /// Whether its data files are encrypted, each with a key the catalog keeps
    /// (MG-REQ-0543.2). A new catalog is made so.
    pub encrypted: bool,
    /// Who the versions it makes say wrote them (MG-REQ-0552.1); `None` when they say nobody.
    pub writer: Option<Writer>,
}

/// Who writes to a DuckLake catalog, as its versions say (MG-REQ-0552.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writer {
    /// Who asked for it, as the audit log names them.
    pub who: String,
    /// The id of its run.
    pub run_id: String,
}

/// The schema of a PostgreSQL database that holds the catalog of a store (MG-REQ-0532.3).
const POSTGRES_SCHEMA: &str = "warehouse";

impl DuckLakeCatalog {
    /// The connection of its database, when the catalog is in PostgreSQL.
    #[must_use]
    pub fn postgres(&self) -> Option<&str> {
        self.metadata.strip_prefix("postgres:")
    }

    /// The file of its database, when the catalog is in SQLite.
    #[must_use]
    pub fn sqlite(&self) -> Option<&str> {
        self.metadata.strip_prefix("sqlite:")
    }

    /// The schema of its database that holds the tables of the catalog.
    #[must_use]
    pub fn schema(&self) -> &'static str {
        if self.postgres().is_some() {
            POSTGRES_SCHEMA
        } else {
            "main"
        }
    }

    /// The tables of the catalog itself, as a connection that attached it reads them.
    #[must_use]
    pub fn tables(&self) -> SqlText {
        catalog_tables(&self.alias, self.schema())
    }
}

/// The prefix DuckLake gives the alias of the metadata of the catalog it attaches.
const METADATA_PREFIX: &str = "__ducklake_metadata_";

/// The tables, in the schema `schema`, of the catalog that a connection attached as `alias`.
#[must_use]
pub fn catalog_tables(alias: &str, schema: &str) -> SqlText {
    quote_qualified(&[&format!("{METADATA_PREFIX}{alias}"), schema])
}

impl fmt::Debug for DuckLakeCatalog {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DuckLakeCatalog")
            .field("alias", &self.alias)
            .field("metadata", &"<hidden>")
            .field("data_path", &self.data_path)
            .field("encrypted", &self.encrypted)
            .finish()
    }
}

/// How a connection attaches a DuckLake catalog: read-write at its latest snapshot by
/// default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DuckLakeAccess {
    /// Whether the catalog is attached `READ_ONLY`, so that nothing can be written to it.
    pub read_only: bool,
    /// The snapshot the catalog is attached at, as `SNAPSHOT_VERSION`; `None` attaches its
    /// latest snapshot.
    pub snapshot: Option<i64>,
}
