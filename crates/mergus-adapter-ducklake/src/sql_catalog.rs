//! A DuckLake catalog a session attaches, with the name errors give it.

use mergus_ports::DuckLakeCatalog;

/// The store of a project as a session attaches it, with the name its errors give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlCatalog {
    /// The catalog of the store, from [`crate::store_catalog`].
    pub catalog: DuckLakeCatalog,
    /// The name errors give it: its file, or the reference of its secret, never the
    /// secret's value ([`mergus_project::Catalog::name`]).
    pub name: String,
    /// The version a session that only reads it sees; `None` for the latest one.
    pub snapshot: Option<i64>,
}
