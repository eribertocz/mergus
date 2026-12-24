//! Freshness drives runs (MG-REQ-0731) and a table older than its target is in breach
//! (MG-REQ-0732): the age of a gold table with `fresh` is the time since its raw inputs were
//! last checked, and it is due when its age plus the expected duration of a run reaches
//! `fresh`.

mod lineage;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use mergus_contracts::time::{Interval, Unit};
use mergus_ops::{FreshnessFacts, RawTable};
use mergus_ports::Timestamp;
use mergus_project::{Effective, ModelLanguage, Publication};
use serde_json::Value;

pub use lineage::{Lineage, Readers};

use crate::{ReadModel, ReadProject};

/// The warning of a `fresh` target on a table that reads no raw table (MG-REQ-0731.3).
pub const FRESH_WITHOUT_RAW: &str = "MG-0718";

/// A gold table with `fresh`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshTable {
    /// Its model.
    pub model: String,
    /// Its published name, `gold.<schema>.<table>`.
    pub table: String,
    /// Its target as its manifest writes it, `<n>m|h|d` (MG-REQ-0259.2).
    pub fresh_text: String,
    /// Its target.
    pub fresh: Duration,
    /// The raw tables it reads through its lineage; seeds and the tables of `connect` and
    /// `live` sources are not raw tables.
    pub raw: Arc<BTreeSet<RawTable>>,
    /// The models that read each model of its project, for [`FreshTable::downstream`].
    pub readers: Arc<Readers>,
    /// Its model's `owner`, when declared.
    pub owner: Option<String>,
}

impl FreshTable {
    /// The published names of the gold tables downstream of it, walked when asked for: only a
    /// table in breach needs them (MG-REQ-1355.1).
    #[must_use]
    pub fn downstream(&self) -> BTreeSet<String> {
        self.readers.downstream(&self.model)
    }
}

/// What the age of a table says now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    /// The oldest of the times its raw tables were last checked; `None` when one of them was
    /// never checked, or it reads none.
    pub checked_at: Option<Timestamp>,
    /// Its age: now minus `checked_at`.
    pub age: Option<Duration>,
    /// When it becomes due; `None` when it reads no raw table.
    pub due_at: Option<Timestamp>,
    /// Whether it is due now.
    pub due: bool,
    /// Whether it is in breach now: its age exceeds `fresh`.
    pub breach: bool,
}

/// The `fresh` target `text`, a duration in minutes, hours or days (MG-REQ-0384.1); `None`
/// for any other text.
fn target(text: &str) -> Option<Interval> {
    Interval::parse(text).filter(|target| target.shortest_unit() >= Unit::Minute)
}

/// The duration of a `fresh` target; `None` for any text that is not one.
#[must_use]
pub fn fresh_duration(text: &str) -> Option<Duration> {
    target(text).map(|target| target.duration())
}

/// The gold tables of `read` with `fresh`, sorted by model. A table whose lineage passes
/// through a `.py` model whose lineage `read` holds not, because the project's Python could
/// not be started, is not judged (MG-REQ-0731.5).
#[must_use]
pub fn fresh_tables(read: &ReadProject) -> Vec<FreshTable> {
    let published = published_names(read);
    let lineage = Lineage::new(read);
    let mut tables = Vec::new();
    for model in &read.models {
        let name = model.options.name.as_str();
        let (Some(table), Publication::Gold { .. }) =
            (published.get(name), &model.options.publication)
        else {
            continue;
        };
        let Some(fresh) = fresh_text(model).as_deref().and_then(target) else {
            continue;
        };
        if !lineage.is_known(name) {
            continue;
        }
        tables.push(FreshTable {
            model: name.to_owned(),
            table: table.clone(),
            fresh_text: fresh.compact(),
            fresh: fresh.duration(),
            raw: lineage.raw(name),
            readers: lineage.readers(),
            owner: text_option(&model.options.options, "owner"),
        });
    }
    tables.sort_by(|left, right| left.model.cmp(&right.model));
    tables
}

/// The published name of each gold model of `read`, by model.
pub(crate) fn published_names(read: &ReadProject) -> BTreeMap<&str, String> {
    read.layout
        .models
        .iter()
        .filter_map(|model| {
            model
                .published_name()
                .map(|name| (model.name.as_str(), name))
        })
        .collect()
}

/// The `.py` models of `read` whose lineage it did not read, without the project's Python.
fn unread_python(read: &ReadProject) -> BTreeSet<String> {
    if read.python_read {
        return BTreeSet::new();
    }
    read.layout
        .models
        .iter()
        .filter(|model| model.language == ModelLanguage::Python)
        .map(|model| model.name.clone())
        .collect()
}

/// The sources read in `copy` mode, which keep raw tables, by name.
fn copied_sources(read: &ReadProject) -> BTreeSet<String> {
    read.configuration
        .sources
        .iter()
        .filter(|source| {
            let mode = source.file.value.get("mode").and_then(Value::as_str);
            mode.is_none_or(|mode| mode == "copy")
        })
        .map(|source| source.name.clone())
        .collect()
}

/// The raw table `raw.<source>__<table>` of a source of `copied`; of several, the first in name
/// order, so the shortest.
fn raw_table(input: &str, copied: &BTreeSet<String>) -> Option<RawTable> {
    let name = input.strip_prefix("raw.")?;
    name.char_indices().find_map(|(at, _)| {
        let (source, rest) = name.split_at(at);
        let table = rest.strip_prefix("__").filter(|table| !table.is_empty())?;
        copied
            .contains(source)
            .then(|| (source.to_owned(), table.to_owned()))
    })
}

/// The `fresh` target of `model`, as declared.
pub(crate) fn fresh_text(model: &ReadModel) -> Option<String> {
    text_option(&model.options.options, "fresh")
}

/// The text of the option `key`, when it is set.
fn text_option(options: &BTreeMap<String, Effective>, key: &str) -> Option<String> {
    match options.get(key)? {
        Effective::Single(setting) => setting.value.as_str().map(str::to_owned),
        Effective::List(_) => None,
    }
}

/// The age of `table` at `now`, from `facts` (MG-REQ-0731.1, .2, MG-REQ-0732.1).
#[must_use]
pub fn judge(table: &FreshTable, facts: &FreshnessFacts, now: Timestamp) -> Judged {
    if table.raw.is_empty() {
        return Judged {
            checked_at: None,
            age: None,
            due_at: None,
            due: false,
            breach: false,
        };
    }
    let checked: Option<Vec<Timestamp>> = table
        .raw
        .iter()
        .map(|raw| facts.last_checked.get(raw).copied())
        .collect();
    let Some(checked_at) = checked.and_then(|checked| checked.into_iter().min()) else {
        return Judged {
            checked_at: None,
            age: None,
            due_at: Some(now),
            due: true,
            breach: false,
        };
    };
    let age = nanos_between(checked_at, now);
    let expected = facts.expected.unwrap_or(table.fresh / 10);
    let lead = table.fresh.saturating_sub(expected);
    let due_at = add(checked_at, lead);
    Judged {
        checked_at: Some(checked_at),
        age: Some(age),
        due_at: Some(due_at),
        due: now >= due_at,
        breach: age > table.fresh,
    }
}

/// The time from `from` to `to`, zero when `to` is earlier.
fn nanos_between(from: Timestamp, to: Timestamp) -> Duration {
    let nanos = to.unix_nanos().saturating_sub(from.unix_nanos()).max(0);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// `at` plus `duration`.
#[must_use]
pub fn add(at: Timestamp, duration: Duration) -> Timestamp {
    let nanos = i128::try_from(duration.as_nanos()).unwrap_or(i128::MAX);
    Timestamp::from_unix_nanos(at.unix_nanos().saturating_add(nanos))
}

/// The models of `read` with `fresh` that read no raw table, each the warning `MG-0718`
/// (MG-REQ-0731.3), as (model, path).
#[must_use]
pub fn fresh_without_raw(read: &ReadProject) -> Vec<(String, String)> {
    let paths: BTreeMap<&str, &str> = read
        .models
        .iter()
        .map(|model| (model.options.name.as_str(), model.options.path.as_str()))
        .collect();
    fresh_tables(read)
        .into_iter()
        .filter(|table| table.raw.is_empty())
        .filter_map(|table| {
            let path = paths.get(table.model.as_str())?;
            Some((table.model, (*path).to_owned()))
        })
        .collect()
}

/// The reason of each table of `tables` in breach at `now`, by published name
/// (MG-REQ-0732.1, MG-REQ-1121.2).
#[must_use]
pub fn breaches(
    tables: &[FreshTable],
    facts: &FreshnessFacts,
    now: Timestamp,
) -> BTreeMap<String, String> {
    tables
        .iter()
        .filter_map(|table| {
            let judged = judge(table, facts, now);
            let checked_at = judged.checked_at.filter(|_| judged.breach)?;
            let reason =
                mergus_ops::breach_reason(&mergus_catalog::rfc3339(checked_at), &table.fresh_text);
            Some((table.table.clone(), reason))
        })
        .collect()
}

/// `facts` with the `ops.loads` rows `rows` of a run that the ops tables do not hold yet,
/// such as those of the run that ends (MG-REQ-0731.1): a `succeeded` row checks its raw table
/// at its `started_at`.
#[must_use]
pub fn with_loads(
    mut facts: FreshnessFacts,
    rows: &[serde_json::Map<String, Value>],
) -> FreshnessFacts {
    for row in rows {
        let text = |key: &str| row.get(key).and_then(Value::as_str);
        let (Some("succeeded"), Some(source), Some(table), Some(at)) = (
            text("status"),
            text("source"),
            text("table_name"),
            text("started_at").and_then(mergus_catalog::parse_rfc3339),
        ) else {
            continue;
        };
        let key = (source.to_owned(), table.to_owned());
        let newest = facts
            .last_checked
            .get(&key)
            .map_or(at, |known| (*known).max(at));
        facts.last_checked.insert(key, newest);
    }
    facts
}
