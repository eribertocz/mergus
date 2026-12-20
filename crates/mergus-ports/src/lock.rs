//! The lock of a DuckDB session that runs project text (MG-REQ-0134).

/// What a locked session may still reach once its external access is off and its
/// configuration locked (MG-REQ-0134.3), besides the files of the catalogs it attached and its
/// temporary directory, which DuckDB allows by itself. The default allows nothing more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionLock {
    /// The files the session reads, such as its Parquet boundaries, each with the same path
    /// text the session reads it by: DuckDB's `allowed_paths`.
    pub allowed_paths: Vec<String>,
    /// The directories the session reads under, such as the `data_path` of each DuckLake
    /// catalog it attached: DuckDB's `allowed_directories`.
    pub allowed_directories: Vec<String>,
}

/// The kind of access a locked session refused a statement (MG-REQ-0134.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusedAccess {
    /// A local file or directory.
    File,
    /// A URL: a file on a remote host or in an object store.
    Url,
    /// An `ATTACH` of a database.
    Attach,
    /// An `INSTALL` of an extension.
    Install,
    /// A `LOAD` of an extension.
    Load,
    /// A change of a setting.
    Setting,
}

impl RefusedAccess {
    /// Returns what the refused statement asked for, in words that quote nothing of it.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::File => "it asked to read or write a file",
            Self::Url => "it asked to reach a URL",
            Self::Attach => "it asked to attach a database",
            Self::Install => "it asked to install an extension",
            Self::Load => "it asked to load an extension",
            Self::Setting => "it asked to change a setting",
        }
    }
}

impl std::fmt::Display for RefusedAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}
