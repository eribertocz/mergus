//! `[schedule]` and `[[triggers]]` of `project.toml` (MG-REQ-0733): what starts a scheduled
//! run besides the `fresh` of gold tables.

use mergus_contracts::{Text, text};
use std::collections::BTreeSet;
use std::time::Duration;

use jiff::tz::TimeZone;
use serde_json::Value;

use super::convert::{self, Segment};
use super::cron::Cron;
use super::{Configuration, Source, duration};
use crate::ProjectError;
use crate::layout::RAW;
use crate::pauta::comparable;

/// A version of the store, as `--at` names it (MG-REQ-0552.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersionName {
    /// Its number.
    Number(i64),
    /// The last one of a day, `YYYY-MM-DD`, of the time zone of the project.
    Day(String),
    /// The one in force at an instant, in nanoseconds since the epoch.
    Instant(i128),
}

impl Schedule {
    /// The day, `YYYY-MM-DD`, that it is in the time zone of the project `unix_nanos` after the
    /// Unix epoch (MG-REQ-0552.3); `None` for a time out of every calendar.
    #[must_use]
    pub fn day_of(&self, unix_nanos: i128) -> Option<String> {
        let instant = jiff::Timestamp::from_nanosecond(unix_nanos).ok()?;
        Some(self.time_zone.to_datetime(instant).date().to_string())
    }
}

/// The time zone of every `cron` when `[schedule] time_zone` is unset.
pub const DEFAULT_TIME_ZONE: &str = "UTC";
/// The consecutive failed runs that pause the schedule when `pause_after` is unset.
pub const DEFAULT_PAUSE_AFTER: u32 = 3;
/// How often a `source` trigger is checked when `every` is unset.
pub const DEFAULT_EVERY: Duration = Duration::from_secs(15 * 60);
/// The shortest `every` (MG-REQ-0733.1).
const SHORTEST_EVERY: Duration = Duration::from_secs(60);

/// The schedule of a project, which [`super::read_configuration`] has validated.
#[derive(Clone, Debug)]
pub struct Schedule {
    /// The zone in which every `cron` is read.
    pub time_zone: TimeZone,
    /// Its IANA name.
    pub time_zone_name: String,
    /// The consecutive failed runs that pause the schedule (MG-REQ-0737).
    pub pause_after: u32,
    /// The triggers, in the order of the file.
    pub triggers: Vec<Trigger>,
}

/// One `[[triggers]]` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    /// Its name.
    pub name: String,
    /// What fires it.
    pub kind: TriggerKind,
    /// What it loads, computing no model; `None` when it runs the models (MG-REQ-0733.8).
    pub load: Option<TriggerLoad>,
}

/// What a trigger with `load` loads (MG-REQ-0733.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerLoad {
    /// Every table.
    All,
    /// These connections and loaded tables.
    Named(Vec<String>),
}

/// The word that means every table.
const ALL: &str = "all";

impl TriggerLoad {
    /// The connections and tables it names; `None` when it loads all of them.
    #[must_use]
    pub fn names(&self) -> Option<&[String]> {
        match self {
            Self::All => None,
            Self::Named(names) => Some(names),
        }
    }

    /// That of the value of `load`; `None` for a value that says none.
    fn of(value: &Value) -> Option<Self> {
        match value {
            Value::String(all) if all == ALL => Some(Self::All),
            Value::Array(names) if !names.is_empty() => {
                let names = names.iter().map(|name| name.as_str().map(str::to_owned));
                Some(Self::Named(names.collect::<Option<_>>()?))
            }
            _ => None,
        }
    }
}

/// What fires a trigger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    /// The minutes its expression matches (MG-REQ-0733.3).
    Cron(Cron),
    /// New data in a source, checked every `every` (MG-REQ-0733.4).
    Source {
        /// The source name.
        source: String,
        /// How often it is checked.
        every: Duration,
    },
}

impl Configuration {
    /// Returns the schedule of `project.toml`, with the defaults of unset keys.
    #[must_use]
    pub fn schedule(&self) -> Schedule {
        let table = self.project.value.get("schedule");
        let time_zone_name = table
            .and_then(|table| table.get("time_zone"))
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_TIME_ZONE)
            .to_owned();
        let pause_after = table
            .and_then(|table| table.get("pause_after"))
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(DEFAULT_PAUSE_AFTER);
        let triggers = self
            .project
            .value
            .get("triggers")
            .and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(trigger).collect())
            .unwrap_or_default();
        Schedule {
            time_zone: TimeZone::get(&time_zone_name).unwrap_or(TimeZone::UTC),
            time_zone_name,
            pause_after,
            triggers,
        }
    }
}

/// The trigger of a valid entry.
fn trigger(entry: &Value) -> Option<Trigger> {
    let name = entry.get("name")?.as_str()?.to_owned();
    let kind = match (entry.get("cron"), entry.get("source")) {
        (Some(cron), None) => TriggerKind::Cron(Cron::parse(cron.as_str()?).ok()?),
        (None, Some(source)) => TriggerKind::Source {
            source: source.as_str()?.to_owned(),
            every: every_of(entry).ok()?,
        },
        _ => return None,
    };
    let load = match entry.get("load") {
        Some(load) => Some(TriggerLoad::of(load)?),
        None => None,
    };
    Some(Trigger { name, kind, load })
}

/// The `every` of an entry, its default when unset.
fn every_of(entry: &Value) -> Result<Duration, Text> {
    let Some(text) = entry.get("every").and_then(Value::as_str) else {
        return Ok(DEFAULT_EVERY);
    };
    duration::every(text)
        .map(|every| every.duration())
        .filter(|every| *every >= SHORTEST_EVERY)
        .ok_or_else(|| text!("project-every", text))
}

/// Checks `[schedule]` and `[[triggers]]` of `text`, the valid `project.toml` whose JSON is
/// `value`, against the sources of the project, pushing each problem as `MG-0712`
/// (MG-REQ-0733.6).
pub(crate) fn check(
    text: &str,
    value: &Value,
    sources: &[Source],
    problems: &mut Vec<ProjectError>,
) {
    let converted = convert::convert("code/project.toml", text, &mut Vec::new());
    let line = |path: &[Segment]| {
        converted
            .as_ref()
            .and_then(|converted| converted.lines.get(path))
            .map_or(1, |lines| lines.key)
    };
    let mut push = |path: Vec<Segment>, message: Text| {
        problems.push(ProjectError::InvalidSchedule {
            path: "code/project.toml".to_owned(),
            line: line(&path),
            key: convert::dotted(&path),
            message,
        });
    };
    if let Some(message) = zone_problem(value) {
        push(keys(&["schedule", "time_zone"]), message);
    }
    let entries = value.get("triggers").and_then(Value::as_array);
    let mut names = BTreeSet::new();
    for (index, entry) in entries.into_iter().flatten().enumerate() {
        let at = |key: &str| {
            vec![
                Segment::Key("triggers".to_owned()),
                Segment::Index(index),
                Segment::Key(key.to_owned()),
            ]
        };
        if let Some(name) = entry.get("name").and_then(Value::as_str)
            && !names.insert(name)
        {
            push(at("name"), text!("project-trigger-named-twice", name));
        }
        for (key, message) in entry_problems(entry, sources) {
            push(at(key), message);
        }
    }
}

/// What is wrong with `[schedule] time_zone`, if anything (MG-REQ-0733.1).
fn zone_problem(value: &Value) -> Option<Text> {
    let zone = value
        .get("schedule")
        .and_then(|table| table.get("time_zone"))
        .and_then(Value::as_str)?;
    TimeZone::get(zone)
        .is_err()
        .then(|| text!("project-time-zone", zone))
}

/// The problems of one `[[triggers]]` entry, each with the key it is about.
fn entry_problems(entry: &Value, sources: &[Source]) -> Vec<(&'static str, Text)> {
    let mut found = Vec::new();
    match (entry.get("cron"), entry.get("source")) {
        (Some(_), Some(_)) => found.push(("source", text!("project-trigger-both"))),
        (None, None) => found.push(("name", text!("project-trigger-neither"))),
        (Some(cron), None) => {
            if let Err(message) = Cron::parse(cron.as_str().unwrap_or_default()) {
                found.push(("cron", message));
            }
            if entry.get("every").is_some() {
                found.push(("every", text!("project-every-without-source")));
            }
        }
        (None, Some(source)) => {
            let source = source.as_str().unwrap_or_default();
            if let Some(problem) = source_problem(source, sources) {
                found.push(("source", problem));
            }
            if let Err(message) = every_of(entry) {
                found.push(("every", message));
            }
        }
    }
    if let Some(problem) = entry
        .get("load")
        .and_then(|load| load_problem(load, sources))
    {
        found.push(("load", problem));
    }
    found
}

/// What is wrong with the `load` of a trigger, if anything (MG-REQ-0733.8).
fn load_problem(load: &Value, sources: &[Source]) -> Option<Text> {
    let Some(load) = TriggerLoad::of(load) else {
        return Some(text!("project-trigger-load"));
    };
    let connections = sources.iter().map(|source| source.name.clone());
    let tables = sources.iter().flat_map(|source| {
        let tables = source.file.value.get("tables").and_then(Value::as_object);
        let tables = tables.into_iter().flat_map(serde_json::Map::keys);
        tables.map(|table| format!("{RAW}.{}", source.raw_name(table)))
    });
    let known: Vec<String> = connections.chain(tables).collect();
    let is_known = |name: &str| {
        let named = [comparable(name), comparable(&format!("{RAW}.{name}"))];
        let mut known = known.iter().map(|known| comparable(known));
        known.any(|known| named.contains(&known))
    };
    let unknown = load.names()?.iter().find(|name| !is_known(name))?;
    let closest = crate::closest_name(unknown, known.iter().map(String::as_str));
    Some(text!("project-trigger-load-unknown", name = unknown).suggesting(closest))
}

/// Why `name` cannot be the source of a trigger, if it cannot (MG-REQ-0733.4).
fn source_problem(name: &str, sources: &[Source]) -> Option<Text> {
    let Some(source) = sources.iter().find(|source| source.name == name) else {
        let known: Vec<&str> = sources.iter().map(|source| source.name.as_str()).collect();
        let closest = crate::closest_name(name, known.iter().copied());
        return Some(text!("project-trigger-source-unknown", name).suggesting(closest));
    };
    let value = &source.file.value;
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mode = value.get("mode").and_then(Value::as_str).unwrap_or("copy");
    let why = if kind == "rest" {
        Some(text!("project-trigger-rest"))
    } else if mode != "copy" {
        Some(text!("project-trigger-mode"))
    } else if value.get("raw").and_then(Value::as_bool) == Some(false) {
        Some(text!("project-trigger-raw"))
    } else if kind != "files" && !has_incremental_table(value) {
        Some(text!("project-trigger-incremental"))
    } else {
        None
    };
    why.map(|why| text!("project-trigger-source", name, why))
}

/// Whether a database source has a table with `incremental`.
fn has_incremental_table(value: &Value) -> bool {
    value
        .get("tables")
        .and_then(Value::as_object)
        .is_some_and(|tables| {
            tables
                .values()
                .any(|table| table.get("incremental").is_some())
        })
}

fn keys(names: &[&str]) -> Vec<Segment> {
    names
        .iter()
        .map(|name| Segment::Key((*name).to_owned()))
        .collect()
}
