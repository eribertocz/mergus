//! A folder of files grouped into the fewest true tables, by their columns alone
//! (MG-REQ-0464). Nothing here reads a file: each comes with the columns it was found to have.

mod names;
mod write;

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::{BTreeMap, BTreeSet};

use crate::file_options::FileFormat;
use crate::file_types::common_type;
use names::{keys, table_name};

/// The type of a column whose cells are texts, and of one with a type of its own.
const VARCHAR: &str = "VARCHAR";

/// A file, or one sheet of an Excel file, with the columns it was found to have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundTable {
    /// The path relative to the location, with `/`.
    pub path: String,
    /// The format.
    pub format: FileFormat,
    /// The sheet of an Excel file.
    pub sheet: Option<String>,
    /// Each column by its name in the file, with its type; `None` when it holds no value.
    pub columns: Vec<(String, Option<String>)>,
}

/// What a file has of a column of its proposed table (MG-REQ-0464.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Values of its type.
    Present,
    /// No such column.
    Absent,
    /// Values that do not fit its type.
    Unfit,
}

/// One column of a proposed table: a row of the matrix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedColumn {
    /// The name most files give it, the first of them on a tie.
    pub name: String,
    /// The other names that compare equal to it (MG-REQ-0464.4).
    pub others: Vec<String>,
    /// Its type; `None` when no file has a value.
    pub data_type: Option<String>,
    /// What each file of the table has of it, in the order of [`ProposedTable::files`].
    pub files: Vec<Presence>,
}

/// One proposed table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedTable {
    /// Its name, which no other table of the proposal has.
    pub name: String,
    /// The places in [`FolderProposal::files`] of its files, in order.
    pub files: Vec<usize>,
}

/// The tables proposed for a folder. The person changes them with [`FolderProposal::move_file`],
/// [`FolderProposal::split`] and [`FolderProposal::join`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderProposal {
    folder: String,
    files: Vec<FoundTable>,
    tables: Vec<ProposedTable>,
}

/// A change that a proposal cannot take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChangeRefused {
    /// The proposal has no such file or table, or the table does not hold the file.
    Unknown,
    /// The files of a table have one format (MG-REQ-0451).
    Formats,
    /// A split that leaves a table without files.
    Empty,
}

impl Told for ChangeRefused {
    fn text(&self) -> Text {
        match self {
            Self::Unknown => text!("source-unknown"),
            Self::Formats => text!("source-formats"),
            Self::Empty => text!("source-empty"),
        }
    }
}

displayed!(ChangeRefused);

/// Proposes the tables of `files`, found in the folder named `folder` (MG-REQ-0464.1,
/// MG-REQ-0464.2). The proposal is the same in whatever order `files` come.
#[must_use]
pub fn propose_tables(folder: &str, mut files: Vec<FoundTable>) -> FolderProposal {
    files.sort_by(|left, right| (&left.path, &left.sheet).cmp(&(&right.path, &right.sheet)));
    let sets: Vec<BTreeSet<_>> = files
        .iter()
        .map(|file| keys(&file.columns).into_iter().collect())
        .collect();
    // From the largest set to the smallest, then by path.
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|place| (std::cmp::Reverse(sets[*place].len()), *place));
    let mut groups: Vec<(BTreeSet<_>, Vec<usize>)> = Vec::new();
    for place in order {
        let set = &sets[place];
        let joins = groups.iter_mut().find(|(names, members)| {
            let same = members
                .first()
                .is_some_and(|first| files[*first].format == files[place].format);
            let shared = names.intersection(set).count();
            same && shared > 0 && shared * 2 >= names.union(set).count()
        });
        match joins {
            Some((names, members)) => {
                names.extend(set.iter().cloned());
                members.push(place);
            }
            None => groups.push((set.clone(), vec![place])),
        }
    }
    let mut proposal = FolderProposal {
        folder: folder.to_owned(),
        files,
        tables: Vec::new(),
    };
    let mut groups: Vec<Vec<usize>> = groups.into_iter().map(|(_, members)| members).collect();
    for members in &mut groups {
        members.sort_unstable();
    }
    groups.sort();
    let only = groups.len() == 1;
    for members in groups {
        let name = proposal.new_name(&members, only);
        let files = members;
        proposal.tables.push(ProposedTable { name, files });
    }
    proposal
}

impl FolderProposal {
    /// The files, by path and then by sheet.
    #[must_use]
    pub fn files(&self) -> &[FoundTable] {
        &self.files
    }

    /// The tables.
    #[must_use]
    pub fn tables(&self) -> &[ProposedTable] {
        &self.tables
    }

    /// The matrix of the files and the columns of the table at `place` (MG-REQ-0464.3), its
    /// columns as its files first give them; empty for a place without a table.
    #[must_use]
    pub fn columns(&self, place: usize) -> Vec<ProposedColumn> {
        let Some(table) = self.tables.get(place) else {
            return Vec::new();
        };
        let Ok(format) = self.format(place) else {
            return Vec::new();
        };
        let mut order = Vec::new();
        let mut found: BTreeMap<_, BTreeMap<usize, &(String, Option<String>)>> = BTreeMap::new();
        for (member, file) in table.files.iter().enumerate() {
            let columns = &self.files[*file].columns;
            for (key, column) in keys(columns).into_iter().zip(columns) {
                if !found.contains_key(&key) {
                    order.push(key.clone());
                }
                found.entry(key).or_default().insert(member, column);
            }
        }
        order
            .iter()
            .filter_map(|key| found.get(key))
            .map(|cells| proposed(format, cells, table.files.len()))
            .collect()
    }

    /// Moves the file at `file` to the table at `to`. A table left without files is dropped.
    ///
    /// # Errors
    ///
    /// Fails when there is no such file or table, or when the table has another format.
    pub fn move_file(&mut self, file: usize, to: usize) -> Result<(), ChangeRefused> {
        let moved = self.files.get(file).ok_or(ChangeRefused::Unknown)?.format;
        if self.format(to)? != moved {
            return Err(ChangeRefused::Formats);
        }
        for (place, table) in self.tables.iter_mut().enumerate() {
            table.files.retain(|held| *held != file);
            if place == to {
                table.files.push(file);
                table.files.sort_unstable();
            }
        }
        self.tables.retain(|table| !table.files.is_empty());
        Ok(())
    }

    /// Takes `files` out of the table at `table` into a new one, the last, and returns its
    /// place.
    ///
    /// # Errors
    ///
    /// Fails when the table does not hold every one of `files`, and when either table would be
    /// without files.
    pub fn split(&mut self, table: usize, files: &[usize]) -> Result<usize, ChangeRefused> {
        let from = self.tables.get(table).ok_or(ChangeRefused::Unknown)?;
        let taken: BTreeSet<usize> = files.iter().copied().collect();
        if !taken.iter().all(|file| from.files.contains(file)) {
            return Err(ChangeRefused::Unknown);
        }
        if taken.is_empty() || taken.len() == from.files.len() {
            return Err(ChangeRefused::Empty);
        }
        self.tables[table]
            .files
            .retain(|file| !taken.contains(file));
        let files: Vec<usize> = taken.into_iter().collect();
        let name = self.new_name(&files, false);
        self.tables.push(ProposedTable { name, files });
        Ok(self.tables.len() - 1)
    }

    /// Joins the table at `other` to the one at `table`, which keeps its name.
    ///
    /// # Errors
    ///
    /// Fails when there are no two such tables, or when their formats differ.
    pub fn join(&mut self, table: usize, other: usize) -> Result<(), ChangeRefused> {
        if table == other {
            return Err(ChangeRefused::Unknown);
        }
        if self.format(table)? != self.format(other)? {
            return Err(ChangeRefused::Formats);
        }
        let files = std::mem::take(&mut self.tables[other].files);
        self.tables[table].files.extend(files);
        self.tables[table].files.sort_unstable();
        self.tables.remove(other);
        Ok(())
    }

    /// The format of the files of the table at `table`.
    fn format(&self, table: usize) -> Result<FileFormat, ChangeRefused> {
        let table = self.tables.get(table).ok_or(ChangeRefused::Unknown)?;
        let first = table.files.first().ok_or(ChangeRefused::Empty)?;
        Ok(self.files[*first].format)
    }

    /// The name of a table of `members`, that of the folder when it is the `only` one.
    fn new_name(&self, members: &[usize], only: bool) -> String {
        let members: Vec<&FoundTable> = members.iter().map(|place| &self.files[*place]).collect();
        let taken: Vec<&str> = self
            .tables
            .iter()
            .map(|table| table.name.as_str())
            .collect();
        table_name(only.then_some(self.folder.as_str()), &members, &taken)
    }
}

/// The column that the files of a table of `members` files of `format` give as `cells`, each by
/// its place.
fn proposed(
    format: FileFormat,
    cells: &BTreeMap<usize, &(String, Option<String>)>,
    members: usize,
) -> ProposedColumn {
    let name = most(cells.values().map(|(name, _)| name)).unwrap_or_default();
    let mut others: Vec<String> = Vec::new();
    for (other, _) in cells.values() {
        if *other != name && !others.contains(other) {
            others.push(other.clone());
        }
    }
    let types = cells.values().filter_map(|(_, given)| given.as_deref());
    let data_type = column_type(format, types);
    let presence = |member: usize| match cells.get(&member) {
        None => Presence::Absent,
        Some((_, Some(given))) if !fits(format, given, data_type.as_deref()) => Presence::Unfit,
        Some(_) => Presence::Present,
    };
    ProposedColumn {
        name,
        others,
        files: (0..members).map(presence).collect(),
        data_type,
    }
}

/// The type most files give, the first on a tie, widened by those that reach it without
/// becoming text.
fn column_type<'a>(
    format: FileFormat,
    types: impl Iterator<Item = &'a str> + Clone,
) -> Option<String> {
    let most = most(types.clone())?;
    Some(types.fold(most, |held, given| {
        let common = common(format, &held, given);
        if common == VARCHAR { held } else { common }
    }))
}

/// The type that the first load gives a column of `left` in one file of `format` and of `right` in
/// another. The type of an Excel column is that of all its cells (MG-REQ-0461.3).
fn common(format: FileFormat, left: &str, right: &str) -> String {
    let both = |one, other| (left, right) == (one, other) || (left, right) == (other, one);
    match format {
        FileFormat::Excel if both("BIGINT", "DOUBLE") => "DOUBLE".to_owned(),
        _ => common_type(left, right),
    }
}

/// Whether the values of a file of `format`, of the type `given`, fit a column of type `held`.
fn fits(format: FileFormat, given: &str, held: Option<&str>) -> bool {
    let fits = |held| given == held || held != VARCHAR && common(format, held, given) == held;
    held.is_some_and(fits)
}

/// The value most of `values` have, the first of them on a tie.
fn most<T: AsRef<str>>(values: impl Iterator<Item = T>) -> Option<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for value in values {
        match counts.iter_mut().find(|(held, _)| held == value.as_ref()) {
            Some((_, count)) => *count += 1,
            None => counts.push((value.as_ref().to_owned(), 1)),
        }
    }
    let top = counts.iter().map(|(_, count)| *count).max()?;
    let first = counts.into_iter().find(|(_, count)| *count == top);
    first.map(|(value, _)| value)
}
