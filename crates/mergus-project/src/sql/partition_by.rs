//! `partition_by` in DuckDB syntax, `date_trunc('<grain>', <column>)`, and its deprecated form
//! `<column>:<grain>` (MG-REQ-0658).

use std::fmt;
use std::ops::Range;
use std::path::Path;

use mergus_ports::{FileSystem, PortError};
use toml::de::{DeTable, DeValue};

use crate::is_valid_name;

/// The grains of a period (MG-REQ-0658).
const GRAINS: [&str; 5] = ["day", "week", "month", "quarter", "year"];

/// The option that gives the period of each row (MG-REQ-0658), as a folder `mergus.toml` names
/// it.
pub const PARTITION_BY: &str = "partition_by";

/// The period column of a model and the grain of its periods. It shows as
/// `date_trunc('<grain>', <column>)`, the form of every option and message Mergus writes
/// (MG-REQ-0658.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartitionBy {
    /// The column, a name of MG-REQ-0305.
    pub column: String,
    /// The grain: `day`, `week`, `month`, `quarter` or `year`.
    pub grain: String,
}

impl PartitionBy {
    /// Reads the value of `partition_by` in either form; `None` for any other expression
    /// (MG-REQ-0658.1).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::expression(text).or_else(|| Self::deprecated(text))
    }

    /// Reads `date_trunc('<grain>', <column>)`, `date_trunc` in any case, with any space around
    /// its parts.
    fn expression(text: &str) -> Option<Self> {
        let text = text.trim();
        let (name, arguments) = text.split_once('(')?;
        if !name.trim_end().eq_ignore_ascii_case("date_trunc") {
            return None;
        }
        let (grain, column) = arguments.strip_suffix(')')?.split_once(',')?;
        let grain = grain.trim().strip_prefix('\'')?.strip_suffix('\'')?;
        Self::of(column.trim(), grain)
    }

    /// Reads the deprecated `<column>:<grain>` (MG-REQ-0658.2).
    fn deprecated(text: &str) -> Option<Self> {
        let (column, grain) = text.split_once(':')?;
        Self::of(column, grain)
    }

    fn of(column: &str, grain: &str) -> Option<Self> {
        (is_valid_name(column) && GRAINS.contains(&grain)).then(|| Self {
            column: column.to_owned(),
            grain: grain.to_owned(),
        })
    }
}

impl fmt::Display for PartitionBy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "date_trunc('{}', {})", self.grain, self.column)
    }
}

/// One `partition_by` written in the deprecated form (MG-REQ-0658.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeprecatedPartition {
    /// The path of its file, relative to the project root, separated by `/`.
    pub path: String,
    /// The line of its value, from 1.
    pub line: usize,
    /// Its key, dotted from the root of the file.
    pub key: String,
    /// The bytes of its value in the file, quotes included.
    pub span: Range<usize>,
    /// What it means, which shows as the new form.
    pub by: PartitionBy,
}

/// Returns every `partition_by` in the deprecated form of the folder `mergus.toml` files of the
/// project at `root`: the files in walking order, those of each in the order of its text. A
/// file that is not UTF-8 or not TOML has none: stage 1 reports it.
///
/// # Errors
///
/// Fails when a folder or a file cannot be read.
pub fn deprecated_partitions(
    files: &dyn FileSystem,
    root: &Path,
) -> Result<Vec<DeprecatedPartition>, PortError> {
    let mut found = Vec::new();
    let models = root.join("models");
    if files.exists(&models)? {
        folder(files, &models, "models", &mut found)?;
    }
    Ok(found)
}

/// Adds the deprecated forms of the folder at `directory`, named `name` from the root, then of
/// its subfolders. A directory is an entry the port can list.
fn folder(
    files: &dyn FileSystem,
    directory: &Path,
    name: &str,
    found: &mut Vec<DeprecatedPartition>,
) -> Result<(), PortError> {
    let mut subfolders = Vec::new();
    for entry in files.list_dir(directory)? {
        let entry_name = entry.file_name().unwrap_or_default().to_string_lossy();
        let path = format!("{name}/{entry_name}");
        if files.list_dir(&entry).is_ok() {
            subfolders.push((entry, path));
        } else if entry_name == "mergus.toml"
            && let Ok(text) = String::from_utf8(files.read(&entry)?)
        {
            found.extend(in_file(&path, &text));
        }
    }
    for (entry, path) in subfolders {
        folder(files, &entry, &path, found)?;
    }
    Ok(())
}

/// The deprecated forms of the file at `path` holding `text`, in the order of the text.
fn in_file(path: &str, text: &str) -> Vec<DeprecatedPartition> {
    let Ok(root) = DeTable::parse(text) else {
        return Vec::new();
    };
    let mut found: Vec<DeprecatedPartition> = root
        .get_ref()
        .iter()
        .filter_map(|(section, table)| {
            let DeValue::Table(table) = table.get_ref() else {
                return None;
            };
            let value = table.get(PARTITION_BY)?;
            let by = PartitionBy::deprecated(value.get_ref().as_str()?)?;
            let span = value.span();
            Some(DeprecatedPartition {
                path: path.to_owned(),
                line: text[..span.start].matches('\n').count() + 1,
                key: format!("{}.{PARTITION_BY}", section.get_ref()),
                span,
                by,
            })
        })
        .collect();
    found.sort_by_key(|partition| partition.span.start);
    found
}
