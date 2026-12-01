//! The level of each gold table (`publish/levels.md`, MG-REQ-0911) and its guarantee
//! (`storage/profiles.md`, MG-REQ-0522).

use std::collections::BTreeMap;
use std::fmt;

use mergus_adapter::{Capabilities, Versioning};
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_plan::{Plan, Storage};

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
/// storage (MG-REQ-0522.1): every profile of the MVP names the DuckLake adapter, which keeps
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
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::Verified => None,
            Self::Correct => {
                Some("copy over an unversioned store: no rollback or per-version audit")
            }
            Self::Live => Some("live mode: no summaries"),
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
