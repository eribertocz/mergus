//! Selections (MG-REQ-1305): which models a command works on, and why each one is selected.
//!
//! The words of a selection form a union; the selectors of one word, joined by commas, an
//! intersection; `--exclude` removes what its own selection selects.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::{Text, text};
use mergus_project::{Effective, ReadModel, ReadProject};

use crate::compute::is_raw;
use crate::{CycleError, named_model};

/// The selected models, by name, each with the reasons it is selected, sorted.
pub type Selected = BTreeMap<String, BTreeSet<Text>>;

/// The project and its changed models.
type Seen<'s> = (&'s ReadProject, &'s BTreeSet<String>);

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
/// Fails with [`CycleError::InvalidSelector`] for a word that is not a selector, and with
/// [`CycleError::UnknownName`] for a model or a source the project does not have.
pub fn select(
    project: &ReadProject,
    words: &[&str],
    exclude: Option<&str>,
    changed: &BTreeSet<String>,
) -> Result<Selected, CycleError> {
    let project = (project, changed);
    let words = split(words);
    let mut selected = if words.is_empty() {
        project
            .0
            .models
            .iter()
            .map(|model| {
                let reason = BTreeSet::from([text!("cycle-select-every")]);
                (model.options.name.clone(), reason)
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

/// The lowercase names of the raw tables that a run of `words` loads (MG-REQ-0757.1): `None`, every
/// one, without a selection; those that a selected model and what it comes from read, where a word
/// asks for what it comes from; every table of a source that a word names; and none for a model
/// alone. `exclude` and `changed` are those of [`select`], which made `selected`.
///
/// # Errors
///
/// Fails as [`select`] does.
pub(crate) fn raw_reached(
    project: &ReadProject,
    (words, exclude): (&[&str], Option<&str>),
    changed: &BTreeSet<String>,
    selected: &Selected,
) -> Result<Option<BTreeSet<String>>, CycleError> {
    let words = split(words);
    if words.is_empty() {
        return Ok(exclude.map(|_| raw_inputs(project, selected.keys())));
    }
    let mut reached = BTreeSet::new();
    for word in words {
        let selectors: Vec<Selector> = word
            .split(',')
            .map(|part| parse(word, part))
            .collect::<Result<_, _>>()?;
        if selectors.iter().any(|selector| selector.upstream) {
            let of_word = intersection((project, changed), word)?;
            let models = of_word.keys().filter(|name| selected.contains_key(*name));
            reached.extend(raw_inputs(project, models));
        }
        let tables = project.configuration.loaded_tables();
        for selector in &selectors {
            if let Method::Source(source) = &selector.method {
                let of_source = tables.iter().filter(|table| table.source == *source);
                reached.extend(of_source.map(|table| table.raw().to_lowercase()));
            }
        }
    }
    Ok(Some(reached))
}

/// The lowercase names by which `models` read raw.
pub fn raw_inputs<'n>(
    project: &ReadProject,
    models: impl IntoIterator<Item = &'n String>,
) -> BTreeSet<String> {
    let models: BTreeSet<&String> = models.into_iter().collect();
    let read = project.models.iter();
    read.filter(|model| models.contains(&model.options.name))
        .flat_map(|model| &model.inputs)
        .filter(|input| is_raw(input))
        .map(|input| input.to_lowercase())
        .collect()
}

/// Every word of `words`, a quoted word split at its spaces.
fn split<'a>(words: &[&'a str]) -> Vec<&'a str> {
    words
        .iter()
        .flat_map(|word| word.split_whitespace())
        .collect()
}

/// The union of what each word selects.
fn union(project: Seen<'_>, words: &[&str]) -> Result<Selected, CycleError> {
    let mut selected = Selected::new();
    for word in words {
        for (name, reasons) in intersection(project, word)? {
            selected.entry(name).or_default().extend(reasons);
        }
    }
    Ok(selected)
}

/// The intersection of the selectors of `word`, joined by commas.
fn intersection(project: Seen<'_>, word: &str) -> Result<Selected, CycleError> {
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
fn parse(word: &str, text: &str) -> Result<Selector, CycleError> {
    let invalid = |reason| CycleError::InvalidSelector {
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
        return Err(invalid(text!("cycle-select-no-model")));
    }
    if core.contains('+') {
        return Err(invalid(text!("cycle-select-plus")));
    }
    let method = match core.split_once(':') {
        None if core == CHANGED => Method::Changed,
        None => Method::Model(core.to_owned()),
        Some((_, "")) => return Err(invalid(text!("cycle-select-no-value"))),
        Some(("tag", value)) => Method::Tag(value.to_owned()),
        Some(("source", value)) => Method::Source(value.to_owned()),
        Some(("path", value)) => Method::Path(value.trim_end_matches('/').to_owned()),
        Some(_) => return Err(invalid(text!("cycle-select-methods"))),
    };
    Ok(Selector {
        upstream,
        method,
        downstream,
    })
}

/// The models `selector` selects, with their reasons.
fn matches((project, changed): Seen<'_>, selector: &Selector) -> Result<Selected, CycleError> {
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
                let reason = text!("cycle-select-upstream", name);
                selected.entry(found.to_owned()).or_default().insert(reason);
            }
        }
        if selector.downstream {
            for found in walk(&neighbors, name, Direction::Down) {
                let reason = text!("cycle-select-downstream", name);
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
) -> Result<BTreeMap<String, Text>, CycleError> {
    let matching = |reason: Text, matches: &dyn Fn(&ReadModel) -> bool| {
        let found = project.models.iter().filter(|model| matches(model));
        found
            .map(|model| (model.options.name.clone(), reason.clone()))
            .collect()
    };
    Ok(match method {
        Method::Model(name) => {
            let name = &named_model(project, name)?.options.name;
            BTreeMap::from([(name.clone(), text!("cycle-select-named"))])
        }
        Method::Tag(tag) => matching(text!("cycle-select-tag", tag), &|model| {
            tags(model).contains(tag.as_str())
        }),
        Method::Source(source) => {
            let sources = project.configuration.sources.iter();
            let sources: BTreeSet<&str> = sources.map(|source| source.name.as_str()).collect();
            if !sources.contains(source.as_str()) {
                return Err(CycleError::unknown("source", source, sources.into_iter()));
            }
            let loaded = project.configuration.loaded_tables();
            let loaded = loaded.iter().filter(|table| table.source == *source);
            matching(text!("cycle-select-source", source), &|model| {
                let mut tables = loaded.clone();
                tables.any(|table| model.inputs.iter().any(|input| table.is_called(input)))
            })
        }
        Method::Path(path) => matching(text!("cycle-select-path", path), &|model| {
            let file = &model.options.path;
            file == path || file.starts_with(&format!("{path}/"))
        }),
        Method::Changed => {
            let reason = text!("cycle-select-changed");
            let changed = changed.iter();
            changed.map(|name| (name.clone(), reason.clone())).collect()
        }
    })
}

/// The tags of `model`: the items of its effective `tags` option.
fn tags(model: &ReadModel) -> BTreeSet<&str> {
    match model.options.options.get("tags") {
        Some(Effective::List(items)) => items
            .iter()
            .filter_map(|item| item.value.as_str())
            .collect(),
        _ => BTreeSet::new(),
    }
}

#[cfg(test)]
thread_local! {
    /// The models and dependencies this test looked at (MG-REQ-1355.4).
    static VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts `more` models or dependencies looked at.
#[cfg(test)]
fn visit(more: usize) {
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
    fn new(project: &'a ReadProject) -> Self {
        let mut inputs: BTreeMap<&str, Vec<&str>> = project
            .models
            .iter()
            .map(|model| (model.options.name.as_str(), Vec::new()))
            .collect();
        let mut readers = BTreeMap::new();
        for model in &project.models {
            #[cfg(test)]
            visit(1 + model.inputs.len());
            let name = model.options.name.as_str();
            let read = model.inputs.iter().map(String::as_str);
            let read: Vec<&str> = read.filter(|input| inputs.contains_key(input)).collect();
            for input in &read {
                let of: &mut Vec<&str> = readers.entry(*input).or_default();
                of.push(name);
            }
            inputs.insert(name, read);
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
