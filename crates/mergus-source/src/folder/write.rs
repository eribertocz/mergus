//! The source file that a proposal writes (MG-REQ-0464.4, MG-REQ-0464.5).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::Value;

use super::names::keys;
use super::{FolderProposal, FoundTable, ProposedTable};
use crate::file_options::FileFormat;

impl FolderProposal {
    /// The file `code/sources/<name>.toml` that reads the tables from `location`: an ordinary one,
    /// that no load groups again.
    #[must_use]
    pub fn source_file(&self, location: &str) -> String {
        let mut text = format!("kind = \"files\"\nlocation = {}\n", quoted(location));
        for (place, table) in self.tables.iter().enumerate() {
            let files: Vec<&FoundTable> = table.files.iter().map(|at| &self.files[*at]).collect();
            let format = files.first().map_or(FileFormat::Csv, |file| file.format);
            let _ = write!(
                text,
                "\n[tables.{}]\npath = {}\nformat = \"{}\"\n",
                table.name,
                list(&self.paths(table)),
                name(format)
            );
            if let Some(sheets) = self.sheets(&files) {
                let _ = writeln!(text, "sheet = {}", list(&sheets));
            }
            let renames = self.renames(place);
            if !renames.is_empty() {
                let _ = writeln!(text, "\n[tables.{}.rename]", table.name);
            }
            for (from, to) in renames {
                let _ = writeln!(text, "{} = {}", quoted(&from), quoted(&to));
            }
        }
        text
    }

    /// The `path` of `table`: `<folder>/*.<extension>` where the table has every file that
    /// matches it, so that the next one is read too, and the files elsewhere.
    fn paths(&self, table: &ProposedTable) -> Vec<String> {
        let own: BTreeSet<&str> = table
            .files
            .iter()
            .map(|at| self.files[*at].path.as_str())
            .collect();
        let mut paths = BTreeSet::new();
        for path in &own {
            let whole = glob(path).filter(|glob| {
                self.files
                    .iter()
                    .filter(|file| crate::glob::matches(glob, &file.path))
                    .all(|file| own.contains(file.path.as_str()))
            });
            paths.insert(whole.unwrap_or_else(|| literal(path)));
        }
        paths.into_iter().collect()
    }

    /// The `sheet` of a table of `files`; `None` when each file has one table alone, whose sheet
    /// needs no name.
    fn sheets<'a>(&'a self, files: &[&'a FoundTable]) -> Option<Vec<String>> {
        let of = |path: &'a str| self.files.iter().filter(move |file| file.path == path);
        if files.iter().all(|file| of(&file.path).count() == 1) {
            return None;
        }
        let mut sheets = Vec::new();
        for sheet in files.iter().filter_map(|file| file.sheet.as_ref()) {
            let everywhere = files
                .iter()
                .all(|file| of(&file.path).any(|other| other.sheet.as_ref() == Some(sheet)));
            // A file may lack a sheet that a glob names (MG-REQ-0462.3).
            let entry = if everywhere {
                sheet.clone()
            } else {
                as_glob(sheet)
            };
            if !sheets.contains(&entry) {
                sheets.push(entry);
            }
        }
        Some(sheets)
    }

    /// The `rename` of the table at `table`: each name that compares equal to that of its
    /// column, unless one file gives both, for those are two columns.
    fn renames(&self, table: usize) -> BTreeMap<String, String> {
        let twice: BTreeSet<&String> = self.tables[table]
            .files
            .iter()
            .flat_map(|at| {
                let columns = &self.files[*at].columns;
                let keys = keys(columns);
                let repeats: BTreeSet<String> = keys
                    .iter()
                    .filter(|(_, before)| *before > 0)
                    .map(|(name, _)| name.clone())
                    .collect();
                let of = keys.into_iter().zip(columns);
                of.filter(move |((name, _), _)| repeats.contains(name))
                    .map(|(_, (name, _))| name)
            })
            .collect();
        let columns = self.columns(table);
        let mut renames = BTreeMap::new();
        for column in &columns {
            for other in column.others.iter().filter(|other| !twice.contains(other)) {
                renames.insert(other.clone(), column.name.clone());
            }
        }
        renames
    }
}

/// `<folder>/*.<extension>` of `path`; `None` without an extension.
fn glob(path: &str) -> Option<String> {
    let (folder, name) = match path.rsplit_once('/') {
        Some((folder, name)) => (format!("{}/", literal(folder)), name),
        None => (String::new(), path),
    };
    let (_, extension) = name.split_once('.')?;
    Some(format!("{folder}*.{}", literal(extension)))
}

/// `path` as a glob that matches it alone.
fn literal(path: &str) -> String {
    let mut literal = String::new();
    for character in path.chars() {
        if "*?[".contains(character) {
            let _ = write!(literal, "[{character}]");
        } else {
            literal.push(character);
        }
    }
    literal
}

/// `sheet` as a glob that matches it alone.
fn as_glob(sheet: &str) -> String {
    let literal = literal(sheet);
    let mut characters = literal.chars();
    match characters.next() {
        Some(first) if literal == sheet => format!("[{first}]{}", characters.as_str()),
        _ => literal,
    }
}

/// The value of `format` that `format` is written as.
fn name(format: FileFormat) -> &'static str {
    match format {
        FileFormat::Parquet => "parquet",
        FileFormat::Csv => "csv",
        FileFormat::Json => "json",
        FileFormat::Excel => "excel",
    }
}

/// `text` as a TOML string, which a JSON one is but for the character DEL.
fn quoted(text: &str) -> String {
    Value::from(text).to_string().replace('\u{7f}', "\\u007F")
}

/// `texts` as a TOML string, or as a list when they are not one.
fn list(texts: &[String]) -> String {
    let quoted: Vec<String> = texts.iter().map(|text| quoted(text)).collect();
    match quoted.as_slice() {
        [one] => one.clone(),
        _ => format!("[{}]", quoted.join(", ")),
    }
}
