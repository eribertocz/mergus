//! The files and folders a command creates, checked before any is written, and only listed
//! with `--dry-run` (MG-REQ-1350.3).

use mergus_contracts::Text;
use std::path::{Path, PathBuf};

use mergus_cycle::CycleError;
use mergus_ports::{Database, DatabaseLocation, FileSystem, SqlText};

use crate::commands::error::CommandError;

/// One thing to create, its path relative to the root of the plan, with `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// A folder, and every missing parent.
    Folder(String),
    /// A file with its text; its missing parent folders are created with it.
    File(String, String),
    /// A DuckDB file built by these statements; its missing parent folders are created with
    /// it.
    Database(String, Vec<SqlText>),
}

/// What a command creates under `root`, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) root: PathBuf,
    pub(crate) entries: Vec<Entry>,
}

impl Plan {
    /// Fails with [`CommandError::FileExists`] for the first file that already exists.
    ///
    /// # Errors
    ///
    /// Also fails with [`CommandError::Unreadable`] when the file system cannot tell.
    pub(crate) fn check(&self, files: &dyn FileSystem) -> Result<(), CommandError> {
        for entry in &self.entries {
            if let Entry::File(path, _) | Entry::Database(path, _) = entry
                && exists(files, &self.root.join(path))?
            {
                return Err(CommandError::FileExists { path: path.clone() });
            }
        }
        Ok(())
    }

    /// Every file it creates, and every folder that does not exist yet followed by `/`.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError::Unreadable`] when the file system cannot tell whether a folder
    /// exists.
    pub(crate) fn paths(&self, files: &dyn FileSystem) -> Result<Vec<String>, CommandError> {
        let mut paths = Vec::new();
        for entry in &self.entries {
            match entry {
                Entry::File(path, _) | Entry::Database(path, _) => paths.push(path.clone()),
                Entry::Folder(path) => {
                    if !exists(files, &self.root.join(path))? {
                        paths.push(format!("{path}/"));
                    }
                }
            }
        }
        Ok(paths)
    }

    /// Creates every entry, in order; a DuckDB file on `database`.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError::Unwritable`] for the first entry the file system or DuckDB
    /// refuses, and with [`CycleError::NoDatabase`] for a DuckDB file without `database`.
    pub(crate) fn apply(
        &self,
        files: &dyn FileSystem,
        database: Option<&dyn Database>,
    ) -> Result<(), CommandError> {
        for entry in &self.entries {
            let (path, result) = match entry {
                Entry::Folder(path) => (path, files.create_dir_all(&self.root.join(path))),
                Entry::File(path, text) => {
                    let full = self.root.join(path);
                    let parent = full.parent().unwrap_or(&self.root);
                    let result = files
                        .create_dir_all(parent)
                        .and_then(|()| files.write(&full, text.as_bytes()));
                    (path, result)
                }
                Entry::Database(path, statements) => {
                    let database = database.ok_or(CycleError::NoDatabase)?;
                    let full = self.root.join(path);
                    let parent = full.parent().unwrap_or(&self.root);
                    let result = files.create_dir_all(parent).and_then(|()| {
                        let mut connection = database.connect(&DatabaseLocation::File(full))?;
                        statements
                            .iter()
                            .try_for_each(|sql| connection.execute(sql, &[]).map(|_| ()))
                    });
                    (path, result)
                }
            };
            result.map_err(|error| CommandError::Unwritable {
                path: path.clone(),
                message: Text::verbatim(error.to_string()),
            })?;
        }
        Ok(())
    }
}

fn exists(files: &dyn FileSystem, path: &Path) -> Result<bool, CommandError> {
    files
        .exists(path)
        .map_err(|error| CommandError::Unreadable(error.text()))
}

/// `text` as a TOML basic string, quoted and escaped (TOML 1.0).
pub(crate) fn toml_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            '\r' => quoted.push_str("\\r"),
            control if control.is_control() => {
                quoted.push_str(&format!("\\u{:04X}", u32::from(control)));
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::toml_string;

    #[test]
    fn toml_strings_are_escaped() {
        assert_eq!(toml_string("gold"), "\"gold\"");
        assert_eq!(
            toml_string("a\"b\\c\nd\u{7f}"),
            "\"a\\\"b\\\\c\\nd\\u007F\""
        );
    }
}
