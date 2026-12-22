//! Freshness drives runs (MG-REQ-0731) and a table older than its target is in breach
//! (MG-REQ-0732): the age of a gold table with `fresh` is the time since its raw inputs were
//! last checked, and it is due when its age plus the expected duration of a run reaches
//! `fresh`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use mergus_ops::{FreshnessFacts, RawTable};
use mergus_ports::Timestamp;
use mergus_project::{Effective, ModelLanguage, Publication};
use serde_json::Value;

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
    /// Its target, as declared.
    pub fresh_text: String,
    /// Its target.
    pub fresh: Duration,
    /// The raw tables it reads through its lineage; seeds and the tables of `connect` and
    /// `live` sources are not raw tables.
    pub raw: BTreeSet<RawTable>,
    /// The published names of the gold tables downstream of it.
    pub downstream: BTreeSet<String>,
    /// Its model's `owner`, when declared.
    pub owner: Option<String>,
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

/// The duration of a `fresh` target: a positive integer followed by `m`, `h` or `d`
/// (MG-REQ-0366.5); `None` for any other text.
#[must_use]
pub fn fresh_duration(text: &str) -> Option<Duration> {
    let split = text.len().checked_sub(1)?;
    let (number, unit) = (text.get(..split)?, text.get(split..)?);
    let per_unit = match unit {
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return None,
    };
    mergus_project::parse_positive(number)?
        .checked_mul(per_unit)
        .map(Duration::from_secs)
}

/// The gold tables of `read` with `fresh`, sorted by model. A table whose lineage passes
/// through a `.py` model whose lineage `read` holds not, because the project's Python could
/// not be started, is not judged (MG-REQ-0731.5).
#[must_use]
pub fn fresh_tables(read: &ReadProject) -> Vec<FreshTable> {
    let inputs: BTreeMap<&str, &[String]> = read
        .models
        .iter()
        .map(|model| (model.options.name.as_str(), model.inputs.as_slice()))
        .collect();
    let published = published_names(read);
    let copied = copied_sources(read);
    let unread = unread_python(read);
    let mut tables = Vec::new();
    for model in &read.models {
        let name = model.options.name.as_str();
        let (Some(table), Publication::Gold { .. }) =
            (published.get(name), &model.options.publication)
        else {
            continue;
        };
        let Some(fresh_text) = fresh_text(model) else {
            continue;
        };
        let Some(fresh) = fresh_duration(&fresh_text) else {
            continue;
        };
        let graph = Graph {
            inputs: &inputs,
            published: &published,
            copied: &copied,
        };
        if unread.contains(name) || graph.upstream(name).iter().any(|up| unread.contains(up)) {
            continue;
        }
        let (raw, downstream) = (graph.raw(name), graph.downstream(name));
        tables.push(FreshTable {
            model: name.to_owned(),
            table: table.clone(),
            fresh_text,
            fresh,
            raw,
            downstream,
            owner: text_option(&model.options.options, "owner"),
        });
    }
    tables.sort_by(|left, right| left.model.cmp(&right.model));
    tables
}

/// The raw tables `model` of `read` reads through its lineage (MG-REQ-0731.1), as
/// `mergus why` lists them (MG-REQ-0740.2); seeds and the tables of `connect` and `live`
/// sources are not raw tables.
#[must_use]
pub fn raw_tables(read: &ReadProject, model: &str) -> BTreeSet<RawTable> {
    let inputs: BTreeMap<&str, &[String]> = read
        .models
        .iter()
        .map(|model| (model.options.name.as_str(), model.inputs.as_slice()))
        .collect();
    let published = published_names(read);
    let copied = copied_sources(read);
    Graph {
        inputs: &inputs,
        published: &published,
        copied: &copied,
    }
    .raw(model)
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

/// The model graph of a project, which the lineage of a gold table is walked through.
struct Graph<'g> {
    /// The tables each model reads, by model.
    inputs: &'g BTreeMap<&'g str, &'g [String]>,
    /// The published name of each gold model.
    published: &'g BTreeMap<&'g str, String>,
    /// The sources that keep raw tables.
    copied: &'g BTreeSet<String>,
}

impl Graph<'_> {
    /// The models `model` reads through its lineage, read or not.
    fn upstream(&self, model: &str) -> BTreeSet<String> {
        walk(model, |name| {
            self.inputs
                .get(name)
                .map(|inputs| {
                    inputs
                        .iter()
                        .filter(|input| inputs_of(input))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    /// The raw tables `model` reads through its lineage.
    fn raw(&self, model: &str) -> BTreeSet<RawTable> {
        let upstream = self.upstream(model);
        upstream
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(model))
            .filter_map(|name| self.inputs.get(name))
            .flat_map(|inputs| inputs.iter())
            .filter_map(|input| raw_table(input, self.copied))
            .collect()
    }

    /// The published names of the gold tables downstream of `model`.
    fn downstream(&self, model: &str) -> BTreeSet<String> {
        walk(model, |name| {
            self.inputs
                .iter()
                .filter(|(_, inputs)| inputs.iter().any(|input| input == name))
                .map(|(reader, _)| (*reader).to_owned())
                .collect()
        })
        .iter()
        .filter_map(|name| self.published.get(name.as_str()).cloned())
        .collect()
    }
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

/// Whether `input` names a model rather than a raw table.
fn inputs_of(input: &str) -> bool {
    !input.starts_with("raw.")
}

/// Every model reached from `start` by `next`, without `start`.
fn walk(start: &str, next: impl Fn(&str) -> Vec<String>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![start.to_owned()];
    while let Some(model) = pending.pop() {
        for reached in next(&model) {
            if reached != start && found.insert(reached.clone()) {
                pending.push(reached);
            }
        }
    }
    found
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

/// The raw table `raw.<source>__<table>` of a source of `copied`.
fn raw_table(input: &str, copied: &BTreeSet<String>) -> Option<RawTable> {
    let name = input.strip_prefix("raw.")?;
    copied.iter().find_map(|source| {
        name.strip_prefix(source.as_str())
            .and_then(|rest| rest.strip_prefix("__"))
            .filter(|table| !table.is_empty())
            .map(|table| (source.clone(), table.to_owned()))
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
    let tables = fresh_tables(read);
    tables
        .iter()
        .filter(|table| table.raw.is_empty())
        .filter_map(|table| {
            read.models
                .iter()
                .find(|model| model.options.name == table.model)
                .map(|model| (table.model.clone(), model.options.path.clone()))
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
