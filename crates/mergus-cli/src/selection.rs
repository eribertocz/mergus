//! Selections (MG-REQ-1305): which models a command works on, and why each one is selected.
//!
//! The words of a selection form a union; the selectors of one word, joined by commas, an
//! intersection; `--exclude` removes what its own selection selects.

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_events_v1::{CommandResult, SelectedModel};
use mergus_project::closest_name;

use crate::error::CliError;
use crate::models::Project;
use crate::output::no_result;

/// The selected models, by name, each with the reasons it is selected, sorted.
pub(crate) type Selected = BTreeMap<String, BTreeSet<String>>;

/// The project and its changed models.
type Seen<'s> = (&'s Project, &'s BTreeSet<String>);

/// The selector of the changed models.
const CHANGED: &str = "changed";

/// What one selector matches, before `+`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Method {
    Model(String),
    Tag(String),
    Source(String),
    Path(String),
    Changed,
}

/// One selector: a method, with or without its upstream and downstream models.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Selector {
    upstream: bool,
    method: Method,
    downstream: bool,
}

/// Whether `changed` is among the selectors of `words` or `exclude`: the caller then gives
/// [`select`] the changed models.
pub(crate) fn asks_changed(words: &[&str], exclude: Option<&str>) -> bool {
    let words = words.iter().copied().chain(exclude);
    words
        .flat_map(|word| word.split(|c: char| c == ',' || c.is_whitespace()))
        .any(|selector| selector.trim_matches('+') == CHANGED)
}

/// Selects the models of `project` that `words` select, without those `exclude` selects, with
/// `changed` the models without a result of their current fingerprint. No word selects every
/// model.
///
/// # Errors
///
/// Fails with [`CliError::InvalidSelector`] for a word that is not a selector, and with
/// [`CliError::UnknownName`] for a model or a source the project does not have.
pub(crate) fn select(
    project: &Project,
    words: &[&str],
    exclude: Option<&str>,
    changed: &BTreeSet<String>,
) -> Result<Selected, CliError> {
    let project = (project, changed);
    let words = split(words);
    let mut selected = if words.is_empty() {
        project
            .0
            .models
            .iter()
            .map(|model| {
                let reason = BTreeSet::from(["no selection: every model".to_owned()]);
                (model.name().to_owned(), reason)
            })
            .collect()
    } else {
        union(project, &words)?
    };
    if let Some(exclude) = exclude {
        for name in union(project, &split(&[exclude]))?.keys() {
            selected.remove(name);
        }
    }
    Ok(selected)
}

/// The text `mergus ls` prints: one line per selected model, `<model>: <reasons>`.
pub(crate) fn listing(selected: &Selected) -> String {
    selected
        .iter()
        .map(|(name, reasons)| {
            let reasons: Vec<&str> = reasons.iter().map(String::as_str).collect();
            format!("{name}: {}\n", reasons.join("; "))
        })
        .collect()
}

/// What `mergus ls` prints, as data (MG-REQ-0265).
pub(crate) fn listed(selected: &Selected) -> CommandResult {
    let models = selected.iter().map(|(name, reasons)| SelectedModel {
        name: name.clone(),
        reasons: reasons.iter().cloned().collect(),
    });
    CommandResult {
        models: Some(models.collect()),
        ..no_result()
    }
}

/// Every word of `words`, a quoted word split at its spaces.
fn split<'a>(words: &[&'a str]) -> Vec<&'a str> {
    words
        .iter()
        .flat_map(|word| word.split_whitespace())
        .collect()
}

/// The union of what each word selects.
fn union(project: Seen<'_>, words: &[&str]) -> Result<Selected, CliError> {
    let mut selected = Selected::new();
    for word in words {
        for (name, reasons) in intersection(project, word)? {
            selected.entry(name).or_default().extend(reasons);
        }
    }
    Ok(selected)
}

/// The intersection of the selectors of `word`, joined by commas.
fn intersection(project: Seen<'_>, word: &str) -> Result<Selected, CliError> {
    let mut parts = word.split(',');
    let first = parts.next().unwrap_or_default();
    let mut selected = matches(project, &parse(word, first)?)?;
    for part in parts {
        let other = matches(project, &parse(word, part)?)?;
        selected.retain(|name, _| other.contains_key(name));
        for (name, reasons) in &mut selected {
            reasons.extend(other.get(name).into_iter().flatten().cloned());
        }
    }
    Ok(selected)
}

/// Parses one selector of `word`.
fn parse(word: &str, text: &str) -> Result<Selector, CliError> {
    let invalid = |reason| CliError::InvalidSelector {
        given: word.to_owned(),
        reason,
    };
    let (upstream, rest) = match text.strip_prefix('+') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (downstream, core) = match rest.strip_suffix('+') {
        Some(core) => (true, core),
        None => (false, rest),
    };
    if core.is_empty() {
        return Err(invalid("it names no model"));
    }
    if core.contains('+') {
        return Err(invalid("`+` comes only first or last"));
    }
    let method = match core.split_once(':') {
        None if core == CHANGED => Method::Changed,
        None => Method::Model(core.to_owned()),
        Some((_, "")) => return Err(invalid("the method has no value")),
        Some(("tag", value)) => Method::Tag(value.to_owned()),
        Some(("source", value)) => Method::Source(value.to_owned()),
        Some(("path", value)) => Method::Path(value.trim_end_matches('/').to_owned()),
        Some(_) => return Err(invalid("the methods are `tag:`, `source:` and `path:`")),
    };
    Ok(Selector {
        upstream,
        method,
        downstream,
    })
}

/// The models `selector` selects, with their reasons.
fn matches((project, changed): Seen<'_>, selector: &Selector) -> Result<Selected, CliError> {
    let base = base((project, changed), &selector.method)?;
    let mut selected: Selected = base
        .iter()
        .map(|(name, reason)| (name.clone(), BTreeSet::from([reason.clone()])))
        .collect();
    if !(selector.upstream || selector.downstream) {
        return Ok(selected);
    }
    let neighbors = Neighbors::new(project);
    for name in base.keys() {
        if selector.upstream {
            for found in walk(&neighbors, name, Direction::Up) {
                let reason = format!("upstream of `{name}`");
                selected.entry(found.to_owned()).or_default().insert(reason);
            }
        }
        if selector.downstream {
            for found in walk(&neighbors, name, Direction::Down) {
                let reason = format!("downstream of `{name}`");
                selected.entry(found.to_owned()).or_default().insert(reason);
            }
        }
    }
    Ok(selected)
}

/// The models `method` matches, each with its reason.
fn base(
    (project, changed): Seen<'_>,
    method: &Method,
) -> Result<BTreeMap<String, String>, CliError> {
    let names = project.models.iter().map(|model| model.name());
    let found: BTreeMap<String, String> = match method {
        Method::Model(name) => {
            if project.model(name).is_none() {
                return Err(unknown("model", name, names));
            }
            BTreeMap::from([(name.clone(), "named".to_owned())])
        }
        Method::Tag(tag) => project
            .models
            .iter()
            .filter(|model| model.tags().contains(tag))
            .map(|model| (model.name().to_owned(), format!("has tag `{tag}`")))
            .collect(),
        Method::Source(source) => {
            if !project.sources.contains(source) {
                return Err(unknown(
                    "source",
                    source,
                    project.sources.iter().map(String::as_str),
                ));
            }
            let prefix = format!("raw.{source}__");
            project
                .models
                .iter()
                .filter(|model| model.inputs.iter().any(|input| input.starts_with(&prefix)))
                .map(|model| (model.name().to_owned(), format!("reads source `{source}`")))
                .collect()
        }
        Method::Path(path) => project
            .models
            .iter()
            .filter(|model| model.path() == path || model.path().starts_with(&format!("{path}/")))
            .map(|model| (model.name().to_owned(), format!("is under `{path}`")))
            .collect(),
        Method::Changed => changed
            .iter()
            .map(|name| {
                let reason = "changed: no result of `prod` is available";
                (name.clone(), reason.to_owned())
            })
            .collect(),
    };
    Ok(found)
}

/// The error for a `kind` named `given` that is not among `names`.
pub(crate) fn unknown<'a>(
    kind: &'static str,
    given: &str,
    names: impl Iterator<Item = &'a str>,
) -> CliError {
    CliError::UnknownName {
        kind,
        given: given.to_owned(),
        closest: closest_name(given, names).map(str::to_owned),
    }
}

#[cfg(test)]
thread_local! {
    /// The models and dependencies this test looked at (MG-REQ-1355.4).
    pub(crate) static VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts `more` models or dependencies looked at.
#[cfg(test)]
pub(crate) fn visit(more: usize) {
    VISITS.set(VISITS.get() + more);
}

/// Which way [`walk`] follows the models.
#[derive(Clone, Copy)]
enum Direction {
    /// To the models a model reads.
    Up,
    /// To the models that read it.
    Down,
}

/// The models a [`walk`] follows, read once for each selection (MG-REQ-1355.1).
struct Neighbors<'a> {
    /// The models of the project each model reads.
    inputs: BTreeMap<&'a str, Vec<&'a str>>,
    /// The models that read each model.
    readers: BTreeMap<&'a str, Vec<&'a str>>,
}

impl<'a> Neighbors<'a> {
    /// The neighbors of every model of `project`.
    fn new(project: &'a Project) -> Self {
        let mut inputs: BTreeMap<&str, Vec<&str>> = project
            .models
            .iter()
            .map(|model| (model.name(), Vec::new()))
            .collect();
        let mut readers = BTreeMap::new();
        for model in &project.models {
            #[cfg(test)]
            visit(1 + model.inputs.len());
            let read = model.inputs.iter().map(String::as_str);
            let read: Vec<&str> = read.filter(|input| inputs.contains_key(input)).collect();
            for input in &read {
                let of: &mut Vec<&str> = readers.entry(*input).or_default();
                of.push(model.name());
            }
            inputs.insert(model.name(), read);
        }
        Self { inputs, readers }
    }

    /// The models next to `name` going `direction`.
    fn of(&self, name: &str, direction: Direction) -> &[&'a str] {
        let next = match direction {
            Direction::Up => self.inputs.get(name),
            Direction::Down => self.readers.get(name),
        };
        let next = next.map(Vec::as_slice).unwrap_or_default();
        #[cfg(test)]
        visit(1 + next.len());
        next
    }
}

/// Every model reached from the model `start` going `direction`, without `start`.
fn walk<'a>(neighbors: &Neighbors<'a>, start: &str, direction: Direction) -> BTreeSet<&'a str> {
    let mut found = BTreeSet::new();
    let mut pending = vec![start];
    while let Some(name) = pending.pop() {
        for model in neighbors.of(name, direction) {
            if *model != start && found.insert(*model) {
                pending.push(model);
            }
        }
    }
    found
}
