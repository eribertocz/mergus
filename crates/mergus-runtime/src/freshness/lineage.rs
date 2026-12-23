//! The lineage of the models of a project, computed in one walk that visits each model and
//! each dependency once (MG-REQ-1355.1): the raw tables each model reads, directly or not, and
//! the gold tables downstream of it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mergus_ops::RawTable;

use super::{copied_sources, published_names, raw_table, unread_python};
use crate::ReadProject;

/// What the lineage of one model reaches.
#[derive(Clone, Debug, Default)]
struct Reached {
    /// The raw tables it reads; shared with an upstream model that reads the same ones.
    raw: Arc<BTreeSet<RawTable>>,
    /// Whether it passes through a `.py` model whose lineage the project does not hold.
    unread: bool,
}

/// The models that read each model, and the published names of the gold ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Readers {
    /// The names of the models that read a model, by its name.
    readers: BTreeMap<String, Vec<String>>,
    /// The published name of each gold model, by model.
    published: BTreeMap<String, String>,
}

impl Readers {
    /// The published names of the gold tables downstream of `model`.
    pub(super) fn downstream(&self, model: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut pending = vec![model];
        while let Some(name) = pending.pop() {
            #[cfg(test)]
            super::tests::visit(1 + self.readers.get(name).map_or(0, Vec::len));
            for reader in self.readers.get(name).into_iter().flatten() {
                if reader != model && found.insert(reader.as_str()) {
                    pending.push(reader);
                }
            }
        }
        found
            .into_iter()
            .filter_map(|name| self.published.get(name).cloned())
            .collect()
    }
}

/// The lineage of every model of a project.
#[derive(Debug)]
pub struct Lineage<'r> {
    /// What each model reaches, by model.
    reached: BTreeMap<&'r str, Reached>,
    /// The models that read each one.
    readers: Arc<Readers>,
}

/// A model of the walk, with the inputs it has still to follow.
type Open<'r> = (&'r str, std::slice::Iter<'r, String>);

impl<'r> Lineage<'r> {
    /// Walks the models of `read`.
    #[must_use]
    pub fn new(read: &'r ReadProject) -> Self {
        let published = published_names(read)
            .into_iter()
            .map(|(model, name)| (model.to_owned(), name))
            .collect();
        let models = read
            .models
            .iter()
            .map(|model| (model.options.name.as_str(), model.inputs.as_slice()));
        Self::of(
            models.collect(),
            published,
            &copied_sources(read),
            &unread_python(read),
        )
    }

    /// Walks `inputs`, the tables each model reads: the sources of `copied` keep raw tables, and
    /// the models of `unread` have an unknown lineage.
    fn of(
        inputs: BTreeMap<&'r str, &'r [String]>,
        published: BTreeMap<String, String>,
        copied: &BTreeSet<String>,
        unread: &BTreeSet<String>,
    ) -> Self {
        let mut lineage = Self {
            reached: BTreeMap::new(),
            readers: Arc::default(),
        };
        let mut readers: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, reads) in &inputs {
            let distinct: BTreeSet<&String> = reads.iter().collect();
            for input in distinct {
                let of = readers.entry(input.clone()).or_default();
                of.push((*name).to_owned());
            }
        }
        // A model is opened once and closed after the models it reads; stage 1 refuses cycles
        // (MG-REQ-0375).
        let mut opened: BTreeSet<&str> = BTreeSet::new();
        for (start, reads) in &inputs {
            let mut open: Vec<Open<'r>> = Vec::new();
            if opened.insert(start) {
                open.push((start, reads.iter()));
            }
            while let Some((name, pending)) = open.last_mut() {
                let next = pending.find_map(|input| inputs.get_key_value(input.as_str()));
                if let Some((next, reads)) = next {
                    if opened.insert(next) {
                        open.push((next, reads.iter()));
                    }
                    continue;
                }
                let name = *name;
                open.pop();
                let reads = inputs.get(name).copied().unwrap_or_default();
                lineage.close(name, reads, copied, unread.contains(name));
            }
        }
        lineage.readers = Arc::new(Readers { readers, published });
        lineage
    }

    /// Records what `name` reaches: what it `reads` itself and what the models it reads reach.
    fn close(&mut self, name: &'r str, reads: &[String], copied: &BTreeSet<String>, unread: bool) {
        #[cfg(test)]
        super::tests::visit(1 + reads.len());
        let mut raw: Arc<BTreeSet<RawTable>> = Arc::default();
        let mut own = BTreeSet::new();
        let mut unread = unread;
        for input in reads {
            if let Some(table) = raw_table(input, copied) {
                own.insert(table);
            }
            let Some(upstream) = self.reached.get(input.as_str()) else {
                continue;
            };
            unread |= upstream.unread;
            add(&mut raw, &upstream.raw);
        }
        if !own.is_subset(&raw) {
            Arc::make_mut(&mut raw).append(&mut own);
        }
        self.reached.insert(name, Reached { raw, unread });
    }

    /// The raw tables `model` reads through its lineage (MG-REQ-0731.1), as `mergus why` lists
    /// them (MG-REQ-0740.2); seeds and the tables of `connect` and `live` sources are not raw
    /// tables.
    #[must_use]
    pub fn raw(&self, model: &str) -> Arc<BTreeSet<RawTable>> {
        self.reached
            .get(model)
            .map(|reached| Arc::clone(&reached.raw))
            .unwrap_or_default()
    }

    /// Whether the lineage of `model` is known whole (MG-REQ-0731.5).
    pub(super) fn is_known(&self, model: &str) -> bool {
        self.reached.get(model).is_none_or(|found| !found.unread)
    }

    /// The models that read each one.
    pub(super) fn readers(&self) -> Arc<Readers> {
        Arc::clone(&self.readers)
    }
}

/// Adds `more` to `raw`, sharing the larger of the two when it holds the other.
fn add(raw: &mut Arc<BTreeSet<RawTable>>, more: &Arc<BTreeSet<RawTable>>) {
    if Arc::ptr_eq(raw, more) || more.is_empty() {
        return;
    }
    if raw.is_empty() || (raw.len() < more.len() && raw.is_subset(more)) {
        *raw = Arc::clone(more);
    } else if !more.is_subset(raw) {
        Arc::make_mut(raw).extend(more.iter().cloned());
    }
}
