//! A DuckLake catalog a session attaches, with the name errors give it.

use mergus_ports::DuckLakeCatalog;

/// A DuckLake catalog the SQL of a model reads directly, with the name its errors
/// give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlCatalog {
    /// The catalog: raw's, from [`crate::raw_catalog`].
    pub catalog: DuckLakeCatalog,
    /// The name errors give it: its file, or the reference of its secret, never the
    /// secret's value ([`mergus_adapter_ducklake::Catalog::name`]).
    pub name: String,
}

impl SqlCatalog {
    /// `message` with the catalog's metadata, which holds the resolved connection of a
    /// PostgreSQL catalog, replaced by its name (MG-REQ-0515.2).
    #[must_use]
    pub fn redact(&self, message: &str) -> String {
        let metadata = self.catalog.metadata.as_str();
        let connection = ["postgres:", "sqlite:"]
            .into_iter()
            .find_map(|prefix| metadata.strip_prefix(prefix))
            .unwrap_or(metadata);
        [metadata, connection]
            .into_iter()
            .filter(|secret| !secret.is_empty())
            .fold(message.to_owned(), |message, secret| {
                message.replace(secret, &self.name)
            })
    }
}
