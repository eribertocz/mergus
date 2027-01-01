//! What a declaration or its code breaks of Pauta (`vendor/pauta/spec/errors.md`), as an error of
//! Mergus (MG-REQ-0600.4).

use std::fmt;

use mergus_contracts::{Text, Told, displayed, text};

/// A rule of Pauta, by its number: `T203` is `Rule::T203`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[allow(
    missing_docs,
    reason = "each is the rule of its number in vendor/pauta/spec/errors.md"
)]
pub enum Rule {
    T001 = 1,
    T002 = 2,
    T003 = 3,
    T004 = 4,
    T005 = 5,
    T101 = 101,
    T102 = 102,
    T103 = 103,
    T104 = 104,
    T105 = 105,
    T106 = 106,
    T107 = 107,
    T108 = 108,
    T109 = 109,
    T110 = 110,
    T111 = 111,
    T112 = 112,
    T113 = 113,
    T114 = 114,
    T115 = 115,
    T116 = 116,
    T201 = 201,
    T202 = 202,
    T203 = 203,
    T204 = 204,
    T205 = 205,
    T206 = 206,
    T207 = 207,
    T209 = 209,
    T210 = 210,
    /// The change breaks who reads the table, or replaces one that is not its own, and nobody
    /// accepted it.
    T213 = 213,
    T211 = 211,
    T214 = 214,
    T217 = 217,
}

impl Rule {
    /// The `MG-####` code that carries the rule: one for what is wrong in the files, one for what
    /// is wrong between fields, one for data that is not what was promised, and one for the rest.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::T206 | Self::T207 | Self::T209 | Self::T210 => "MG-0660",
            _ if self < Self::T101 => "MG-0658",
            _ if self < Self::T201 => "MG-0659",
            _ => "MG-0661",
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "T{:03}", *self as u16)
    }
}

/// One rule of Pauta that a model breaks, and where.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct Fault {
    /// The rule.
    pub rule: Rule,
    /// The path of the file, relative to the project root, separated by `/`.
    pub path: String,
    /// The line, from 1, when there is one.
    pub line: Option<usize>,
    /// The column of the line, from 1, when there is one.
    pub column: Option<usize>,
    /// What is wrong and what to do.
    pub detail: Text,
}

impl Told for Fault {
    fn text(&self) -> Text {
        let (path, detail, rule) = (&self.path, &self.detail, self.rule.to_string());
        match (self.line, self.column) {
            (None, _) => text!("project-pauta", path, detail, rule),
            (Some(line), None) => text!("project-pauta-line", path, line, detail, rule),
            (Some(line), Some(column)) => {
                text!("project-pauta-column", path, line, column, detail, rule)
            }
        }
    }
}

displayed!(Fault);
