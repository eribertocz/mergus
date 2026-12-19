//! The DuckDB extensions the `Database` port may install and load (MG-REQ-0194).

/// A DuckDB extension the port may install and load (MG-REQ-0194).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Extension {
    /// `ducklake`, for DuckLake catalogs.
    DuckLake,
    /// `postgres`, for PostgreSQL sources (MG-REQ-0196.2).
    Postgres,
    /// `httpfs`, whose crypto module DuckDB needs to write the files of an encrypted DuckLake
    /// catalog (MG-REQ-0515).
    Httpfs,
}

impl Extension {
    /// Returns the name DuckDB installs and loads the extension by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DuckLake => "ducklake",
            Self::Postgres => "postgres",
            Self::Httpfs => "httpfs",
        }
    }
}

/// An extension a connection loaded, with the version DuckDB reports for it
/// (MG-REQ-0194.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedExtension {
    /// The extension.
    pub extension: Extension,
    /// The version DuckDB reports for it once loaded.
    pub version: String,
}
