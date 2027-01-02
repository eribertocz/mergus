//! The walk of `mergus lineage` through the readings of the models, from the root to raw
//! tables or to the last models (MG-REQ-1122.2, MG-REQ-1122.4).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mergus_contracts::Text;
use mergus_contracts::generated::mergus_lineage_v1::{
    Node, NodeKind, NodeLineage, OlderInput, Version,
};
use mergus_contracts::generated::mergus_manifest_v1 as manifest;

use super::read::{RAW, Reader, Reading};
use super::{Direction, Traced};

/// The note of a column of a model in Python (MG-REQ-1122.4).
const PYTHON_NOTE: &str = "ops-no-python-columns";

/// A table, model or raw, and one of its columns or `None` for the whole table.
type Key = (String, Option<String>);

/// What a walk found.
pub(super) struct Found {
    /// The nodes, sorted by id.
    pub(super) nodes: Vec<Node>,
    /// The edges, from the input to the node that reads it, sorted.
    pub(super) edges: BTreeSet<(String, String)>,
    /// The run that reads each raw node, by its id.
    pub(super) raw: BTreeMap<String, Reader>,
}

/// A walk in progress: the nodes and edges found, and the models still to follow.
pub(super) struct Walk<'a> {
    traced: &'a Traced<'a>,
    readings: &'a BTreeMap<String, Reading>,
    nodes: BTreeMap<String, Node>,
    edges: BTreeSet<(String, String)>,
    /// The run that reads each raw node, by its id: that of the first model found reading it.
    raw: BTreeMap<String, Reader>,
    queue: VecDeque<Key>,
}

impl<'a> Walk<'a> {
    /// A walk of `traced` through `readings`, with nothing found yet.
    pub(super) fn new(traced: &'a Traced<'a>, readings: &'a BTreeMap<String, Reading>) -> Self {
        Self {
            traced,
            readings,
            nodes: BTreeMap::new(),
            edges: BTreeSet::new(),
            raw: BTreeMap::new(),
            queue: VecDeque::new(),
        }
    }

    /// Walks from the root to the end and returns the id of the root.
    pub(super) fn run(&mut self) -> String {
        let model = self.traced.model.to_owned();
        let column = self.traced.column.map(str::to_owned);
        let polars = column.is_some() && self.traced.polars.contains(&model);
        let root = self.model(&model, column.as_deref(), polars);
        self.queue.push_back((model, column));
        while let Some((model, column)) = self.queue.pop_front() {
            match self.traced.direction {
                Direction::Upstream => self.inputs(&model, column.as_deref()),
                Direction::Downstream => self.outputs(&model, column.as_deref()),
            }
        }
        root
    }

    /// What the walk found.
    pub(super) fn finish(self) -> Found {
        Found {
            nodes: self.nodes.into_values().collect(),
            edges: self.edges,
            raw: self.raw,
        }
    }

    /// Follows the inputs of `model`, or of its `column`: a column of a model built by a
    /// Polars step is followed at table level (MG-REQ-1122.4).
    fn inputs(&mut self, model: &str, column: Option<&str>) {
        let Some(reading) = self.readings.get(model) else {
            return;
        };
        let to = id(model, column);
        let column = column.filter(|_| !self.traced.polars.contains(model));
        let inputs: BTreeSet<Key> = reading
            .rows
            .iter()
            // A row without a column is of the whole model: its parse gave no column.
            .filter(|row| {
                column.is_none() || row.column.is_none() || row.column.as_deref() == column
            })
            .map(|row| {
                let input_column = column.and(row.input_column.clone());
                (row.input.clone(), input_column)
            })
            .collect();
        for (input, input_column) in inputs {
            let from = if input.starts_with(RAW) {
                let from = self.raw_node(&input, input_column.as_deref());
                self.raw
                    .entry(from.clone())
                    .or_insert_with(|| reading.reader.clone());
                from
            } else {
                self.reach(&input, input_column.as_deref(), false)
            };
            self.edges.insert((from, to.clone()));
        }
    }

    /// Follows the models that read `model`, or its `column`. A model built by a Polars step
    /// reached from a column is followed at table level (MG-REQ-1122.4).
    fn outputs(&mut self, model: &str, column: Option<&str>) {
        let from = id(model, column);
        let readings = self.readings;
        for (output, reading) in readings {
            let reads: Vec<_> = reading
                .rows
                .iter()
                .filter(|row| row.input == model)
                .collect();
            if reads.is_empty() {
                continue;
            }
            let polars = self.traced.polars.contains(output);
            let targets: BTreeSet<Option<String>> = match column {
                Some(_) if polars => BTreeSet::from([None]),
                None => BTreeSet::from([None]),
                Some(column) => reads
                    .iter()
                    .filter(|row| row.input_column.as_deref().is_none_or(|it| it == column))
                    .map(|row| row.column.clone())
                    .collect(),
            };
            for target in targets {
                let to = self.reach(output, target.as_deref(), polars && column.is_some());
                self.edges.insert((from.clone(), to));
            }
        }
    }

    /// The id of the node of `model.column`, added and queued when it is new.
    fn reach(&mut self, model: &str, column: Option<&str>, note: bool) -> String {
        let key = id(model, column);
        if !self.nodes.contains_key(&key) {
            self.model(model, column, note);
            self.queue
                .push_back((model.to_owned(), column.map(str::to_owned)));
        }
        key
    }

    /// Adds the node of `model.column`, with the `data_version` of its manifest entry and,
    /// when `note`, the note of a Polars step; returns its id.
    fn model(&mut self, model: &str, column: Option<&str>, note: bool) -> String {
        let mut entries = self.traced.manifest.tables.iter();
        let entry = entries.find(|entry| entry.name == model);
        let older_inputs = entry
            .and_then(|entry| entry.older_inputs.as_ref())
            .map(|older| {
                let input = |input: &manifest::OlderInput| OlderInput {
                    table: input.table.clone(),
                    loaded_at: input.loaded_at.clone(),
                };
                older.iter().map(input).collect()
            });
        let trust = self.trust(model, entry);
        let version = entry
            .and_then(|entry| entry.data_version.clone())
            .map(|data_version| Version {
                data_version: Some(data_version),
                run_id: None,
                finished_at: None,
                rows: None,
            });
        let key = id(model, column);
        self.nodes.insert(
            key.clone(),
            Node {
                id: key.clone(),
                kind: NodeKind::Model,
                name: model.to_owned(),
                column: column.map(str::to_owned),
                version,
                note: note.then(|| Text::new(PYTHON_NOTE).to_string()),
                older_inputs,
                lineage: trust.as_ref().map(|(lineage, _)| *lineage),
                lineage_cause: trust.and_then(|(_, cause)| cause),
            },
        );
        key
    }

    /// How far the lineage of `model` can be trusted, and why: as its `entry` says, which it was
    /// published with, or as the project does of a model that is not published (MG-REQ-1129.5).
    fn trust(
        &self,
        model: &str,
        entry: Option<&manifest::Table>,
    ) -> Option<(NodeLineage, Option<String>)> {
        let Some(entry) = entry else {
            return self.traced.trust.get(model).cloned();
        };
        let lineage = match entry.lineage? {
            manifest::TableLineage::Complete => NodeLineage::Complete,
            manifest::TableLineage::Partial => NodeLineage::Partial,
            manifest::TableLineage::None => NodeLineage::None,
        };
        Some((lineage, entry.lineage_cause.clone()))
    }

    /// Adds the node of the raw table `table` and its `column`, without its version yet;
    /// returns its id.
    fn raw_node(&mut self, table: &str, column: Option<&str>) -> String {
        let key = id(table, column);
        self.nodes.entry(key.clone()).or_insert_with(|| Node {
            id: key.clone(),
            kind: NodeKind::Raw,
            name: table.to_owned(),
            column: column.map(str::to_owned),
            version: None,
            note: None,
            older_inputs: None,
            lineage: None,
            lineage_cause: None,
        });
        key
    }
}

/// The id of a node: its name, with `.` and its column when it has one.
fn id(name: &str, column: Option<&str>) -> String {
    match column {
        Some(column) => format!("{name}.{column}"),
        None => name.to_owned(),
    }
}
