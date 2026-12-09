//! The `catalog_state` document: period tokens (MG-REQ-0213) and relation versions
//! (MG-REQ-0218); live relations are omitted (MG-REQ-0219).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_contracts::names::catalog::{
    COLUMN, CONTRACT, CONTRACT_VERSION, DOCUMENT_ID, GRAIN, PARTITIONS, PERIOD, RELATIONS,
    ROW_COUNT_ESTIMATE, SCHEMA_DOCUMENT_ID, SOURCE, VERSION, VERSIONS, grain,
};
use mergus_contracts::names::{MENURA_CATALOG_STATE, MENURA_CATALOG_STATE_VERSION};
use serde_json::{Value, json};

use super::error::DocumentError;
use super::schema::token;
use crate::layout::DocumentId;

/// The grain of the periods of a partitioned relation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grain {
    /// `day`.
    Day,
    /// `week`.
    Week,
    /// `month`.
    Month,
    /// `quarter`.
    Quarter,
    /// `year`.
    Year,
}

impl Grain {
    /// The grain named `name`, as `catalog_state` spells it.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        [
            Self::Day,
            Self::Week,
            Self::Month,
            Self::Quarter,
            Self::Year,
        ]
        .into_iter()
        .find(|grain| grain.name() == name)
    }

    /// Its name, as `catalog_state` spells it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => grain::DAY,
            Self::Week => grain::WEEK,
            Self::Month => grain::MONTH,
            Self::Quarter => grain::QUARTER,
            Self::Year => grain::YEAR,
        }
    }
}

/// The token of one period of a partitioned relation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PeriodVersion {
    /// The period, such as `2026-01`.
    pub period: String,
    /// Its token.
    pub token: String,
}

/// What a publication knows about the rows of one period.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeriodRows<'a> {
    /// The period.
    pub period: &'a str,
    /// Its number of rows after the publication.
    pub rows: u64,
    /// Whether any of its rows changed, including a partial correction.
    pub changed: bool,
}

/// How a relation is partitioned, with the tokens of its periods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partitioning {
    /// The partition column.
    pub column: String,
    /// The grain of its periods.
    pub grain: Grain,
    /// The token of each period with rows, from [`period_tokens`].
    pub versions: Vec<PeriodVersion>,
}

/// Returns the period tokens after a publication, by period (MG-REQ-0213): a changed period
/// gets `token`, an unchanged one keeps its token in `previous`, and a period without rows
/// leaves the list. A period absent from `current` is kept unchanged.
///
/// # Errors
///
/// Fails with [`DocumentError::TokenReused`] when a changed period already had `token`, and
/// with [`DocumentError::UnversionedPeriod`] when an unchanged period with rows has no
/// previous token.
pub fn period_tokens(
    previous: &[PeriodVersion],
    current: &[PeriodRows<'_>],
    token: &str,
) -> Result<Vec<PeriodVersion>, DocumentError> {
    let mut tokens: BTreeMap<&str, &str> = previous
        .iter()
        .map(|version| (version.period.as_str(), version.token.as_str()))
        .collect();
    for rows in current {
        let old = tokens.get(rows.period).copied();
        if rows.rows == 0 {
            tokens.remove(rows.period);
        } else if rows.changed {
            if old == Some(token) {
                return Err(DocumentError::TokenReused {
                    period: rows.period.to_owned(),
                });
            }
            tokens.insert(rows.period, token);
        } else if old.is_none() {
            return Err(DocumentError::UnversionedPeriod {
                period: rows.period.to_owned(),
            });
        }
    }
    Ok(tokens
        .into_iter()
        .map(|(period, token)| PeriodVersion {
            period: period.to_owned(),
            token: token.to_owned(),
        })
        .collect())
}

/// Checks that the `data_token` of the partitioned relation `relation` changed if and only if
/// the token of some period changed since `previous`, its data token and period tokens in
/// the previous manifest; a period that joins or leaves the list is a change
/// (MG-REQ-0218.2). A relation without a previous publication passes.
///
/// # Errors
///
/// Fails with [`DocumentError::DataTokenMismatch`] otherwise.
pub fn check_data_token(
    relation: &str,
    previous: Option<(&str, &[PeriodVersion])>,
    data_token: &str,
    versions: &[PeriodVersion],
) -> Result<(), DocumentError> {
    let Some((previous_token, previous_versions)) = previous else {
        return Ok(());
    };
    let before: BTreeSet<&PeriodVersion> = previous_versions.iter().collect();
    let after: BTreeSet<&PeriodVersion> = versions.iter().collect();
    if (before != after) == (previous_token != data_token) {
        Ok(())
    } else {
        Err(DocumentError::DataTokenMismatch {
            relation: relation.to_owned(),
        })
    }
}

/// Builds the `catalog_state` document `id` of the manifest tables `tables`, whose schema is
/// `schema_id`. A `live` table is omitted (MG-REQ-0219). A table in `partitioned`, by name,
/// carries `partitions` with its period tokens (MG-REQ-0218.2); any other carries `version`,
/// whose snapshot is its `data_token` (MG-REQ-0218.1). Tokens take the origin of `id`; a
/// relation's `source` is the table's `name`.
///
/// # Errors
///
/// Fails with [`DocumentError::MissingToken`] when an unpartitioned table that is not live
/// has no `data_token` or no `row_count`.
pub fn catalog_state(
    id: &DocumentId,
    schema_id: &DocumentId,
    tables: &[Table],
    partitioned: &BTreeMap<String, Partitioning>,
) -> Result<Value, DocumentError> {
    let relations = tables
        .iter()
        .filter(|table| !table.live)
        .map(|table| relation_state(&id.origin, table, partitioned.get(&table.name)))
        .collect::<Result<Vec<Value>, DocumentError>>()?;
    Ok(json!({
        CONTRACT: MENURA_CATALOG_STATE,
        CONTRACT_VERSION: MENURA_CATALOG_STATE_VERSION,
        DOCUMENT_ID: token(&id.origin, &id.snapshot),
        SCHEMA_DOCUMENT_ID: token(&schema_id.origin, &schema_id.snapshot),
        RELATIONS: relations,
    }))
}

fn relation_state(
    origin: &str,
    table: &Table,
    partitioning: Option<&Partitioning>,
) -> Result<Value, DocumentError> {
    let missing = || DocumentError::MissingToken {
        relation: table.name.clone(),
    };
    let rows = table.row_count.ok_or_else(missing)?;
    let mut state = json!({SOURCE: table.name, ROW_COUNT_ESTIMATE: rows});
    let (key, value) = match partitioning {
        Some(partitioning) => (PARTITIONS, partitions(origin, partitioning)),
        None => {
            let data_token = table.data_token.as_deref().ok_or_else(missing)?;
            (VERSION, token(origin, data_token))
        }
    };
    if let Some(object) = state.as_object_mut() {
        object.insert(key.to_owned(), value);
    }
    Ok(state)
}

fn partitions(origin: &str, partitioning: &Partitioning) -> Value {
    let versions: Vec<Value> = partitioning
        .versions
        .iter()
        .map(|version| json!({PERIOD: version.period, VERSION: token(origin, &version.token)}))
        .collect();
    json!({
        COLUMN: partitioning.column,
        GRAIN: partitioning.grain.name(),
        VERSIONS: versions,
    })
}
