//! The `data_token` of a table entry (MG-REQ-0251).

use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_contracts::{Text, Told, displayed, text};

use crate::id::ManifestId;

/// What the publication knows about the data of one table, by its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableData<'a> {
    /// Levels A, A-ext and B: the native version at which the table last changed, not the
    /// newest version of its catalog.
    ChangedAt(&'a str),
    /// Levels C and C+: this publication wrote the table.
    Written,
    /// Levels C and C+: this publication did not write the table; its `data_token` in the
    /// previous manifest.
    Kept(&'a str),
    /// Level F: a `live` table, whose data Mergus does not version.
    Live,
}

/// Why a `data_token` cannot be given.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// What is known about the data does not fit the level of the table.
    Mismatch {
        /// The level, as the manifest writes it.
        level: &'static str,
        /// The kind of [`TableData`] given.
        data: Text,
    },
}

impl Told for TokenError {
    fn text(&self) -> Text {
        match self {
            Self::Mismatch { level, data } => text!("catalog-mismatch", level, data),
        }
    }
}

displayed!(TokenError);

/// Returns the `data_token` of a table at `level` published by the manifest `publication`
/// (MG-REQ-0251): for levels A, A-ext and B the native version at which it last changed
/// (MG-REQ-0251.1); for levels C and C+ `publication` when it wrote the table, and the
/// previous token when it did not (MG-REQ-0251.2); for level F none, so the member is absent
/// (MG-REQ-0251.3).
///
/// # Errors
///
/// Fails with [`TokenError::Mismatch`] when `data` does not fit `level`.
pub fn data_token(
    level: TableLevel,
    data: TableData<'_>,
    publication: &ManifestId,
) -> Result<Option<String>, TokenError> {
    match (level, data) {
        (TableLevel::A | TableLevel::AExt | TableLevel::B, TableData::ChangedAt(version)) => {
            Ok(Some(version.to_owned()))
        }
        (TableLevel::C | TableLevel::CPlus, TableData::Written) => {
            Ok(Some(publication.as_str().to_owned()))
        }
        (TableLevel::C | TableLevel::CPlus, TableData::Kept(token)) => Ok(Some(token.to_owned())),
        (TableLevel::F, TableData::Live) => Ok(None),
        (level, data) => Err(TokenError::Mismatch {
            level: level_name(level),
            data: data_name(data),
        }),
    }
}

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

fn data_name(data: TableData<'_>) -> Text {
    match data {
        TableData::ChangedAt(_) => text!("catalog-native-version"),
        TableData::Written => text!("catalog-this-write"),
        TableData::Kept(_) => text!("catalog-previous-token"),
        TableData::Live => text!("catalog-live-data"),
    }
}
