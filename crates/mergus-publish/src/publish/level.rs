//! The level of each gold table (`publish/levels.md`, MG-REQ-0911) and its guarantee
//! (`storage/profiles.md`, MG-REQ-0522).

use mergus_contracts::{Diagnostic, Location, Text, text};
use std::collections::BTreeMap;
use std::fmt;

use mergus_adapter::{Capabilities, Versioning};
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_plan::{Plan, Storage};
use mergus_project::{Layout, Model};

/// How Mergus gets the data of a gold table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableMode {
    /// Mergus computes the table and writes it to gold.
    Copy,
    /// The table is written by another tool and read pinned (`connect`).
    Connect,
    /// The table is read live from its source (`live`).
    Live,
}

/// The level of a table of `mode` stored by an adapter that declares `capabilities`, from
/// the table of `publish/levels.md`: `live` is F, `connect` is A-ext; a copy is A over native
/// versions, B over versions kept as files, C+ without versions but with multi-table
/// transactions, and C without either.
#[must_use]
pub fn table_level(capabilities: &Capabilities, mode: TableMode) -> TableLevel {
    match (mode, capabilities.versioning) {
        (TableMode::Live, _) => TableLevel::F,
        (TableMode::Connect, _) => TableLevel::AExt,
        (TableMode::Copy, Versioning::Native) => TableLevel::A,
        (TableMode::Copy, Versioning::Files) => TableLevel::B,
        (TableMode::Copy, Versioning::None) if capabilities.multi_table_transactions => {
            TableLevel::CPlus
        }
        (TableMode::Copy, Versioning::None) => TableLevel::C,
    }
}

/// The capabilities of the gold adapter that decide a level, known without opening the
/// storage (MG-REQ-0522.1): the store is always written by the DuckLake adapter, which keeps
/// native versions and commits several tables at once.
#[must_use]
pub fn gold_capabilities() -> Capabilities {
    Capabilities {
        versioning: Versioning::Native,
        multi_table_transactions: true,
        ..Capabilities::default()
    }
}

/// Stage 2: the level of every gold table of `plan`, by model, for the gold adapter that
/// declares `capabilities` (MG-REQ-0911). Every published model is a copy: the project
/// declares no `connect` or `live` table yet.
#[must_use]
pub fn plan_levels(plan: &Plan, capabilities: &Capabilities) -> BTreeMap<String, TableLevel> {
    plan.document()
        .steps
        .iter()
        .filter(|step| plan.storage(&step.model) == Some(Storage::Published))
        .map(|step| {
            let level = table_level(capabilities, TableMode::Copy);
            (step.model.clone(), level)
        })
        .collect()
}

/// The guarantee of a gold table (`storage/profiles.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guarantee {
    /// Pinned versions, rollback, audit per version, summaries.
    Verified,
    /// Always correct, no rollback or per-version audit.
    Correct,
    /// Correct and current, no summaries.
    Live,
}

impl Guarantee {
    /// Why the guarantee is not Verified, in the words of `storage/profiles.md`; `None` for
    /// Verified.
    #[must_use]
    pub fn reason(self) -> Option<Text> {
        match self {
            Self::Verified => None,
            Self::Correct => Some(text!("publish-correct")),
            Self::Live => Some(text!("publish-live")),
        }
    }
}

impl fmt::Display for Guarantee {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Verified => "Verified",
            Self::Correct => "Correct",
            Self::Live => "Live",
        })
    }
}

/// The guarantee of a table at `level` (MG-REQ-0522): Verified for `copy` or `connect` over
/// a versioned format (A, A-ext, B), Correct for `copy` over an unversioned store (C, C+),
/// Live for `live` (F).
#[must_use]
pub fn guarantee(level: TableLevel) -> Guarantee {
    match level {
        TableLevel::A | TableLevel::AExt | TableLevel::B => Guarantee::Verified,
        TableLevel::C | TableLevel::CPlus => Guarantee::Correct,
        TableLevel::F => Guarantee::Live,
    }
}

/// The code of the warning of a gold table that is not Verified (MG-REQ-0522.4).
const NOT_VERIFIED: &str = "MG-0509";

/// The guarantee of one gold table (MG-REQ-0522).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoldGuarantee {
    /// The published name, that of its model.
    table: String,
    /// The file of its model, relative to the project root.
    file: String,
    level: TableLevel,
    guarantee: Guarantee,
}

impl GoldGuarantee {
    /// The guarantee of `table`, computed by `file`, at `level`.
    #[must_use]
    pub fn new(table: &str, file: &str, level: TableLevel) -> Self {
        Self {
            table: table.to_owned(),
            file: file.to_owned(),
            level,
            guarantee: guarantee(level),
        }
    }

    /// `guarantee <table>: <Guarantee> (level <level>)`, and `: <reason>` when it is not
    /// Verified (MG-REQ-0522.2, MG-REQ-0522.3).
    #[must_use]
    pub fn line(&self) -> Text {
        let guarantee = text!(
            "publish-guarantee",
            table = &self.table,
            guarantee = self.guarantee.to_string(),
            level = level_name(self.level)
        );
        match self.guarantee.reason() {
            Some(reason) => text!("publish-guarantee-because", guarantee, reason),
            None => guarantee,
        }
    }

    /// The warning of `--json` for a table that is not Verified, located at the first line of
    /// its model; `None` for a Verified table (MG-REQ-0522.4).
    #[must_use]
    pub fn warning(&self) -> Option<Diagnostic> {
        self.guarantee.reason()?;
        Some(Diagnostic {
            location: Some(Location {
                file: self.file.clone(),
                line: Some(1),
                column: None,
            }),
            ..Diagnostic::warning_of_code(NOT_VERIFIED, self.line())
        })
    }
}

/// The guarantee of every gold model of `layout`, in model order. Every gold table is a copy
/// written by the DuckLake adapter (MG-REQ-0522.1).
#[must_use]
pub fn gold_guarantees(layout: &Layout) -> Vec<GoldGuarantee> {
    let level = table_level(&gold_capabilities(), TableMode::Copy);
    layout
        .models
        .iter()
        .filter_map(|model| {
            let is_published = Model::is_published(&model.name);
            is_published.then(|| GoldGuarantee::new(&model.name, &model.path, level))
        })
        .collect()
}

/// The level as the manifest writes it.
fn level_name(level: TableLevel) -> &'static str {
    match level {
        TableLevel::A => "A",
        TableLevel::AExt => "A-ext",
        TableLevel::B => "B",
        TableLevel::C => "C",
        TableLevel::CPlus => "C+",
        TableLevel::F => "F",
    }
}

#[cfg(test)]
mod tests;
