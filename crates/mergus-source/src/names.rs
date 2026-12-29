//! The raw names of the columns of a file (MG-REQ-0455): the name the file or `rename` gives,
//! kept as it is, unless it is taken.

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::BTreeMap;

/// One raw column: the name the file or `rename` gave it, and its raw name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawColumn {
    /// The name the file or `rename` gives, such as `Nombre Cliente`, or `column<p>` for an
    /// empty name.
    pub name: String,
    /// The raw name: `name` itself, or `<name>_<n>` when `name` is taken.
    pub raw: String,
}

/// A name given the raw name `<name>_<n>` because it was taken (MG-REQ-0455.3).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct Renumbered {
    /// The file, by its path relative to the location.
    pub file: String,
    /// The name the file or `rename` gives.
    pub name: String,
    /// The raw name it is stored as.
    pub raw: String,
    /// The name that took it.
    pub taken: String,
}

impl Told for Renumbered {
    fn text(&self) -> Text {
        text!(
            "source-renumbered",
            file = &self.file,
            name = &self.name,
            raw = &self.raw,
            taken = &self.taken
        )
    }
}

displayed!(Renumbered);

/// A `rename` target that equals an existing raw column but for letter case (`MG-0419`,
/// MG-REQ-0455.2).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct RenameCase {
    /// The name in the file that `rename` maps.
    pub name: String,
    /// Its target.
    pub target: String,
    /// The existing raw column.
    pub existing: String,
}

impl RenameCase {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-0419"
    }
}

impl Told for RenameCase {
    fn text(&self) -> Text {
        text!(
            "source-rename-case",
            name = &self.name,
            target = &self.target,
            existing = &self.existing
        )
    }
}

displayed!(RenameCase);

/// One name of a file with the raw column it lands in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigned {
    /// The name and the raw name.
    pub column: RawColumn,
    /// Whether the raw column is new: no raw column of the table has it yet.
    pub new: bool,
    /// The report line when the name was taken.
    pub renumbered: Option<Renumbered>,
}

/// The raw columns of a table while a load gives names: those that exist, each with the
/// name it holds, then those the load adds (MG-REQ-0455.3, MG-REQ-0455.4).
#[derive(Clone, Debug, Default)]
pub struct RawNames {
    /// Every raw column, in order, with the name it holds.
    columns: Vec<RawColumn>,
    /// The columns Mergus adds (MG-REQ-0457, MG-REQ-0512).
    reserved: Vec<String>,
    /// The raw columns the load adds, in order.
    given: Vec<RawColumn>,
    /// The report lines of the names the load renumbered.
    renumbered: Vec<Renumbered>,
}

impl RawNames {
    /// The raw columns `existing` of a table, in order, each with the name it holds, and the
    /// columns Mergus adds, `reserved`.
    #[must_use]
    pub fn new(existing: Vec<RawColumn>, reserved: &[&str]) -> Self {
        Self {
            columns: existing,
            reserved: reserved.iter().map(|name| (*name).to_owned()).collect(),
            given: Vec::new(),
            renumbered: Vec::new(),
        }
    }

    /// Fails when a target of `rename` equals an existing raw column but for letter case
    /// (MG-REQ-0455.2).
    ///
    /// # Errors
    ///
    /// Returns the first such target, in the order of `rename`, as a [`RenameCase`].
    pub fn check_rename(&self, rename: &BTreeMap<String, String>) -> Result<(), RenameCase> {
        for (name, target) in rename {
            let clash = self
                .columns
                .iter()
                .find(|column| column.raw != *target && same(&column.raw, target));
            if let Some(column) = clash {
                return Err(RenameCase {
                    name: name.clone(),
                    target: target.clone(),
                    existing: column.raw.clone(),
                });
            }
        }
        Ok(())
    }

    /// The raw column of each of `names`, the names of `file` in field order: the name
    /// `rename` gives, else the name in the file, an empty one read as `column<p>`. A name
    /// held by a raw column lands in it; a taken name gets `<name>_<n>`, the smallest `n`
    /// from 1 not taken (MG-REQ-0455.1 to .4). Nothing is added until [`RawNames::keep`].
    #[must_use]
    pub fn assign(
        &self,
        file: &str,
        names: &[String],
        rename: &BTreeMap<String, String>,
    ) -> Vec<Assigned> {
        let mut used: Vec<String> = Vec::new();
        let mut assigned = Vec::with_capacity(names.len());
        for (position, in_file) in names.iter().enumerate() {
            let read = if in_file.is_empty() {
                format!("column{position}")
            } else {
                in_file.clone()
            };
            let name = rename.get(&read).cloned().unwrap_or(read);
            let one = self.one(file, name, &used);
            used.push(one.column.raw.clone());
            assigned.push(one);
        }
        assigned
    }

    /// The raw column of `name`, with `used` the raw names given earlier in its file.
    fn one(&self, file: &str, name: String, used: &[String]) -> Assigned {
        let held = self
            .columns
            .iter()
            .find(|column| column.name == name && !used.contains(&column.raw));
        if let Some(column) = held {
            return Assigned {
                column: column.clone(),
                new: false,
                renumbered: None,
            };
        }
        let Some(taken) = self.taken(&name, used) else {
            return Assigned {
                column: RawColumn {
                    raw: name.clone(),
                    name,
                },
                new: true,
                renumbered: None,
            };
        };
        let raw = (1_u64..)
            .map(|number| format!("{name}_{number}"))
            .find(|candidate| self.taken(candidate, used).is_none())
            .unwrap_or_default();
        Assigned {
            renumbered: Some(Renumbered {
                file: file.to_owned(),
                name: name.clone(),
                raw: raw.clone(),
                taken,
            }),
            column: RawColumn { name, raw },
            new: true,
        }
    }

    /// The name that takes `candidate`, letter case aside: a column Mergus adds, a raw
    /// column of the table, or a raw name given earlier in the file; `None` when it is free.
    fn taken(&self, candidate: &str, used: &[String]) -> Option<String> {
        self.reserved
            .iter()
            .chain(self.columns.iter().map(|column| &column.raw))
            .chain(used)
            .find(|name| same(name, candidate))
            .cloned()
    }

    /// Adds `assigned` to the raw columns of the table when it is new, with its report line.
    pub fn keep(&mut self, assigned: Assigned) {
        if !assigned.new || self.columns.iter().any(|c| c.raw == assigned.column.raw) {
            return;
        }
        self.columns.push(assigned.column.clone());
        self.given.push(assigned.column);
        self.renumbered.extend(assigned.renumbered);
    }

    /// Every raw column of the table and of the load, in order, each with the name it holds.
    #[must_use]
    pub fn columns(&self) -> &[RawColumn] {
        &self.columns
    }

    /// The raw columns the load added, in order, each with the name it holds: the rows of
    /// `mergus.raw_columns` (MG-REQ-0455.4).
    #[must_use]
    pub fn given(&self) -> &[RawColumn] {
        &self.given
    }

    /// The report lines of the names the load stored under another raw name
    /// (MG-REQ-0455.3).
    #[must_use]
    pub fn renumbered(&self) -> &[Renumbered] {
        &self.renumbered
    }
}

/// Whether `left` and `right` are equal but for letter case.
fn same(left: &str, right: &str) -> bool {
    left == right || left.to_lowercase() == right.to_lowercase()
}
