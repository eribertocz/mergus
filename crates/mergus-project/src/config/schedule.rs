//! `[schedule]` and `[[triggers]]` of `project.toml` (MG-REQ-0733): what starts a scheduled
//! run besides the `fresh` of gold tables.

use std::collections::BTreeSet;
use std::time::Duration;

use jiff::tz::TimeZone;
use serde_json::Value;

use super::convert::{self, Segment};
use super::cron::Cron;
use super::{Configuration, Source, duration};
use crate::ProjectError;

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
    Some(Trigger { name, kind })
}

/// The `every` of an entry, its default when unset.
fn every_of(entry: &Value) -> Result<Duration, String> {
    let Some(text) = entry.get("every").and_then(Value::as_str) else {
        return Ok(DEFAULT_EVERY);
    };
    duration::every(text)
        .map(|every| every.duration())
        .filter(|every| *every >= SHORTEST_EVERY)
        .ok_or_else(|| {
            format!("`{text}` is not a duration from 1 minute, such as `5 minutes` or `1 hour`")
        })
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
    let converted = convert::convert("project.toml", text, &mut Vec::new());
    let line = |path: &[Segment]| {
        converted
            .as_ref()
            .and_then(|converted| converted.lines.get(path))
            .map_or(1, |lines| lines.key)
    };
    let mut push = |path: Vec<Segment>, message: String| {
        problems.push(ProjectError::InvalidSchedule {
            path: "project.toml".to_owned(),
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
            push(
                at("name"),
                format!("another trigger is named `{name}`; give each trigger its own name"),
            );
        }
        for (key, message) in entry_problems(entry, sources) {
            push(at(key), message);
        }
    }
}

/// What is wrong with `[schedule] time_zone`, if anything (MG-REQ-0733.1).
fn zone_problem(value: &Value) -> Option<String> {
    let zone = value
        .get("schedule")
        .and_then(|table| table.get("time_zone"))
        .and_then(Value::as_str)?;
    TimeZone::get(zone).is_err().then(|| {
        format!(
            "`{zone}` is not a name of the IANA time zone database; write one such as \
             `UTC` or `America/Lima`"
        )
    })
}

/// The problems of one `[[triggers]]` entry, each with the key it is about.
fn entry_problems(entry: &Value, sources: &[Source]) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    match (entry.get("cron"), entry.get("source")) {
        (Some(_), Some(_)) => found.push((
            "source",
            "a trigger has `cron` or `source`, not both; split it into two triggers".to_owned(),
        )),
        (None, None) => found.push((
            "name",
            "the trigger has neither `cron` nor `source`; add exactly one of them".to_owned(),
        )),
        (Some(cron), None) => {
            if let Err(message) = Cron::parse(cron.as_str().unwrap_or_default()) {
                found.push(("cron", message));
            }
            if entry.get("every").is_some() {
                found.push((
                    "every",
                    "`every` is only for a `source` trigger; remove it".to_owned(),
                ));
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
    found
}

/// Why `name` cannot be the source of a trigger, if it cannot (MG-REQ-0733.4).
fn source_problem(name: &str, sources: &[Source]) -> Option<String> {
    let Some(source) = sources.iter().find(|source| source.name == name) else {
        let known: Vec<&str> = sources.iter().map(|source| source.name.as_str()).collect();
        let hint = crate::closest_name(name, known.iter().copied())
            .map_or_else(String::new, |closest| {
                format!("; did you mean `{closest}`?")
            });
        return Some(format!(
            "`{name}` is not a source declared in `sources/`{hint}"
        ));
    };
    let value = &source.file.value;
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mode = value.get("mode").and_then(Value::as_str).unwrap_or("copy");
    let why = if kind == "rest" {
        Some("is a `rest` source")
    } else if mode != "copy" {
        Some("is read in `connect` or `live` mode")
    } else if value.get("raw").and_then(Value::as_bool) == Some(false) {
        Some("has `raw = false`")
    } else if kind != "files" && !has_incremental_table(value) {
        Some("has no table with `incremental`")
    } else {
        None
    };
    why.map(|why| {
        format!(
            "source `{name}` {why}, so it cannot be a trigger; use a `cron` trigger or another \
             source"
        )
    })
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
