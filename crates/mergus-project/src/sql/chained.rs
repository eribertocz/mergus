//! The steps of a `.sql` model as a chain whose order changes (MG-REQ-0377.2 to
//! MG-REQ-0377.5): each reference between steps follows its step, whatever its name becomes.

use mergus_ports::SqlParser;

use super::capture::{Parts, captured, parts};
use super::chain::is_automatic;
use super::name::identifier;
use super::refs::{Reference, Span, references};
use super::steps::automatic;
use super::{KnownTables, WrittenStep, parse};
use crate::{LayoutError, ModelLanguage, StepEditRefusal, StepHeader};

/// The text of a step that has nothing to read.
const CONSTANT: &str = "SELECT 1 AS id";

/// What a reference reads once the operation ends.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Goal {
    /// What it reads as written.
    Kept,
    /// The step with this number, by the name it ends with.
    Step(usize),
    /// Another relation.
    Relation(Relation),
}

/// A relation that is not a step, as a step names it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Relation {
    /// The whole name, as written.
    written: String,
    /// Its table, which its columns are qualified with.
    table: String,
    /// The parts of its name.
    parts: Parts,
    /// What it names in the project, which two ways to write it share.
    named: String,
}

/// One step of the chain, known by its number whatever its place.
struct Link {
    step: WrittenStep,
    /// Its references and what each reads at the end.
    reads: Vec<(Reference, Goal)>,
}

/// The steps of a model while an operation changes them.
pub(super) struct Chained<'a> {
    known: &'a KnownTables,
    parser: &'a dyn SqlParser,
    /// Every step, by number; a new one is added at the end.
    links: Vec<Link>,
    /// The numbers of the steps of the model, in order.
    order: Vec<usize>,
}

impl<'a> Chained<'a> {
    /// The chain of `steps`. The references of a step that DuckDB does not parse are unknown:
    /// its text is kept as written.
    pub(super) fn read(
        steps: Vec<WrittenStep>,
        known: &'a KnownTables,
        parser: &'a dyn SqlParser,
    ) -> Result<Self, LayoutError> {
        let names: Vec<String> = steps.iter().map(|step| step.name.to_lowercase()).collect();
        let mut links = Vec::new();
        for step in steps {
            let tree = parse(&step.text, parser)?;
            let reads = references(&step.text, &tree)
                .into_iter()
                .map(|reference| {
                    let bare = reference.catalog.is_empty() && reference.schema.is_empty();
                    let table = reference.table.to_lowercase();
                    let read = names.iter().position(|name| bare && *name == table);
                    (reference, read.map_or(Goal::Kept, Goal::Step))
                })
                .collect();
            links.push(Link { step, reads });
        }
        Ok(Self {
            known,
            parser,
            order: (0..links.len()).collect(),
            links,
        })
    }

    /// Adds a step directly after the one at the index `after`, or first (MG-REQ-0377.2).
    pub(super) fn add(&mut self, after: Option<usize>) {
        let previous = after.and_then(|after| self.order.get(after).copied());
        let relation = match previous {
            Some(_) => None,
            None => self
                .order
                .first()
                .and_then(|first| self.first_relation(*first)),
        };
        let new = self.template(previous, relation);
        self.insert(new, after.map_or(0, |after| after + 1), previous);
    }

    /// Renames the step at `index` (MG-REQ-0377.3).
    pub(super) fn rename(&mut self, index: usize, to: &str) {
        if let Some(link) = self.order.get(index).and_then(|id| self.links.get_mut(*id)) {
            to.clone_into(&mut link.step.name);
        }
    }

    /// Moves the step at `index` directly after the one at `after`, or first
    /// (MG-REQ-0377.3): the steps around its old place are chained as a delete does, those
    /// around its new place as an add does.
    pub(super) fn shift(&mut self, index: usize, after: Option<usize>) {
        let to = match after {
            Some(after) if after < index => after + 1,
            Some(after) => after,
            None => 0,
        };
        if to == index {
            return;
        }
        let Some((moved, before)) = self.take(index) else {
            return;
        };
        let previous = to.checked_sub(1).and_then(|at| self.order.get(at).copied());
        // What the moved step read before: the step before it, or as a first step a relation.
        let old = match before {
            Some(before) => Some(Goal::Step(before)),
            None => self.first_relation(moved).map(Goal::Relation),
        };
        // What it reads now: the step before it, or as a first step what the first one reads.
        let new = match previous {
            Some(previous) => Some(Goal::Step(previous)),
            None => self
                .order
                .first()
                .and_then(|first| self.first_relation(*first))
                .map(Goal::Relation),
        };
        // The step after its new place is chained on what it reads as written.
        self.insert(moved, to, previous);
        if let (Some(old), Some(new)) = (old, new) {
            self.redirect(moved, &old, &new);
        }
    }

    /// Deletes the step at `index` (MG-REQ-0377.4). Every other step that read it reads what
    /// the step after it reads now: its name is gone, or is the one of another step.
    pub(super) fn delete(&mut self, index: usize) {
        let Some((deleted, before)) = self.take(index) else {
            return;
        };
        let relation = self.first_relation(deleted);
        if self.order.is_empty() {
            let only = self.template(None, relation);
            self.order.push(only);
            return;
        }
        let goal = match before {
            Some(before) => Some(Goal::Step(before)),
            None => relation.map(Goal::Relation),
        };
        for id in self.order.clone() {
            self.leave(id, deleted, goal.as_ref());
        }
    }

    /// Takes the step at `index` out of the order; the step after it reads the one before it,
    /// or as a first step what the step taken read. Returns its number and that of the step
    /// before it.
    fn take(&mut self, index: usize) -> Option<(usize, Option<usize>)> {
        if index >= self.order.len() {
            return None;
        }
        let taken = self.order.remove(index);
        let before = index
            .checked_sub(1)
            .and_then(|at| self.order.get(at).copied());
        let goal = match before {
            Some(before) => Some(Goal::Step(before)),
            None => self.first_relation(taken).map(Goal::Relation),
        };
        if let (Some(next), Some(goal)) = (self.order.get(index).copied(), goal) {
            self.redirect(next, &Goal::Step(taken), &goal);
        }
        Some((taken, before))
    }

    /// Puts the step `id` at `index`, directly after `previous`; the step after it reads it
    /// wherever it read `previous`, or as the former first step its first relation.
    fn insert(&mut self, id: usize, index: usize, previous: Option<usize>) {
        if let Some(next) = self.order.get(index).copied() {
            let read = match previous {
                Some(previous) => Some(Goal::Step(previous)),
                None => self.first_relation(next).map(Goal::Relation),
            };
            if let Some(read) = read {
                self.redirect(next, &read, &Goal::Step(id));
            }
        }
        self.order.insert(index.min(self.order.len()), id);
    }

    /// A new step that reads the step `previous`, the relation `relation` or nothing.
    fn template(&mut self, previous: Option<usize>, relation: Option<Relation>) -> usize {
        const SELECT: &str = "SELECT * FROM ";
        let (name, goal) = match (previous, relation) {
            (Some(previous), _) => ("previous".to_owned(), Goal::Step(previous)),
            (None, Some(relation)) => (relation.written, Goal::Kept),
            (None, None) => (String::new(), Goal::Kept),
        };
        let text = if name.is_empty() {
            CONSTANT.to_owned()
        } else {
            format!("{SELECT}{name}")
        };
        let read = Reference {
            catalog: String::new(),
            schema: String::new(),
            table: name,
            at: (SELECT.len(), text.len()),
            qualifiers: Vec::new(),
        };
        self.links.push(Link {
            step: WrittenStep {
                name: automatic(1),
                language: ModelLanguage::Sql,
                title: None,
                text,
                header: StepHeader::default(),
            },
            reads: match goal {
                Goal::Kept => Vec::new(),
                goal => vec![(read, goal)],
            },
        });
        self.links.len() - 1
    }

    /// The first relation that is not a step and that the step `id` reads, in the order of the
    /// text.
    fn first_relation(&self, id: usize) -> Option<Relation> {
        let link = self.links.get(id)?;
        link.reads.iter().find_map(|(reference, goal)| match goal {
            Goal::Kept => Some(self.relation(&link.step.text, reference)),
            Goal::Relation(relation) => Some(relation.clone()),
            Goal::Step(_) => None,
        })
    }

    /// The relation `reference` of the step whose text is `text` names.
    fn relation(&self, text: &str, reference: &Reference) -> Relation {
        let (catalog, schema, table) = (&reference.catalog, &reference.schema, &reference.table);
        let written = text.get(reference.at.0..reference.at.1).unwrap_or(table);
        let named = self.known.resolve(catalog, schema, table);
        Relation {
            written: written.to_owned(),
            table: table.clone(),
            parts: parts(reference),
            named: named.unwrap_or_else(|| format!("{catalog}.{schema}.{table}").to_lowercase()),
        }
    }

    /// Makes the step `id` read `to` wherever it reads `from`.
    fn redirect(&mut self, id: usize, from: &Goal, to: &Goal) {
        let Some(link) = self.links.get(id) else {
            return;
        };
        let same: Vec<bool> = link
            .reads
            .iter()
            .map(|(reference, goal)| match (from, goal) {
                (Goal::Relation(from), Goal::Kept) => {
                    self.relation(&link.step.text, reference).named == from.named
                }
                (Goal::Relation(from), Goal::Relation(goal)) => goal.named == from.named,
                _ => goal == from,
            })
            .collect();
        if let Some(link) = self.links.get_mut(id) {
            for ((_, goal), _) in link.reads.iter_mut().zip(same).filter(|(_, same)| *same) {
                *goal = to.clone();
            }
        }
    }

    /// Makes the step `id` read `goal` wherever it reads the deleted step `deleted`; without
    /// one its text is left as written.
    fn leave(&mut self, id: usize, deleted: usize, goal: Option<&Goal>) {
        let goal = goal.unwrap_or(&Goal::Kept);
        self.redirect(id, &Goal::Step(deleted), goal);
    }

    /// The steps at the end of the operation, each `_step<N>` with the name of its position and
    /// the last one always with it (MG-REQ-0377.3), or why they cannot be written: a step
    /// would read another table than the operation means.
    pub(super) fn written(self) -> Result<Result<Vec<WrittenStep>, StepEditRefusal>, LayoutError> {
        let names = self.names();
        let mut steps = Vec::new();
        for id in &self.order {
            let (Some(link), Some(name)) = (self.links.get(*id), names.get(*id)) else {
                continue;
            };
            let text = link.rewritten(&names);
            if text != link.step.text {
                let after = references(&text, &parse(&text, self.parser)?);
                if let Some(hidden) = captured(&link.meant(&names), &after) {
                    return Ok(Err(StepEditRefusal::Hidden {
                        step: link.step.name.clone(),
                        name: hidden,
                    }));
                }
            }
            steps.push(WrittenStep {
                name: name.clone(),
                text,
                ..link.step.clone()
            });
        }
        Ok(Ok(steps))
    }

    /// The names of the steps at the end of the operation, by number.
    fn names(&self) -> Vec<String> {
        let steps = self.links.iter().map(|link| link.step.name.clone());
        let mut names: Vec<String> = steps.collect();
        for (index, id) in self.order.iter().enumerate() {
            if let Some(name) = names.get_mut(*id)
                && (is_automatic(name) || index + 1 == self.order.len())
            {
                *name = automatic(index + 1);
            }
        }
        names
    }
}

impl Link {
    /// Each reference with the parts of the name it is meant to read by, `names` being the
    /// names of the steps by number.
    fn meant(&self, names: &[String]) -> Vec<(&Reference, Parts)> {
        let meaning = |(reference, goal): &(Reference, Goal)| match goal {
            Goal::Kept => parts(reference),
            Goal::Relation(relation) => relation.parts.clone(),
            Goal::Step(id) => {
                let name = names.get(*id).unwrap_or(&reference.table);
                [String::new(), String::new(), name.to_lowercase()]
            }
        };
        let reads = self.reads.iter();
        reads.map(|read| (&read.0, meaning(read))).collect()
    }

    /// The text of the step with each reference that changes named by `names`, the names of
    /// the steps by number. A name that stays the same keeps its bytes.
    fn rewritten(&self, names: &[String]) -> String {
        let mut changes: Vec<(Span, String)> = Vec::new();
        for (reference, goal) in &self.reads {
            let (whole, qualifier) = match goal {
                Goal::Kept => continue,
                Goal::Step(id) => match names.get(*id) {
                    Some(name) if !name.eq_ignore_ascii_case(&reference.table) => {
                        (identifier(name), identifier(name))
                    }
                    _ => continue,
                },
                Goal::Relation(relation) => (relation.written.clone(), identifier(&relation.table)),
            };
            changes.push((reference.at, whole));
            let qualifiers = reference.qualifiers.iter();
            changes.extend(qualifiers.map(|at| (*at, qualifier.clone())));
        }
        changes.sort_unstable();
        let mut text = self.step.text.clone();
        for ((start, end), name) in changes.into_iter().rev() {
            text.replace_range(start..end, &name);
        }
        text
    }
}
