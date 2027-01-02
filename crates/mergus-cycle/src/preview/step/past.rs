//! A preview on the tables of a version of before (MG-REQ-0680.5): the model as its code is now,
//! with every table that it reads as that version had it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mergus_contracts::{Diagnostic, text};
use mergus_project::{ReadModel, ReadProject};

use super::{Preview, Upstream, salted};
use crate::Stop;
use crate::compute::{run_inputs, stored, work};
use crate::find_model;
use crate::planning::{Left, schemas};

/// The tables of a version of the store.
pub(super) struct Past {
    /// Its number.
    number: i64,
    /// The file of the table of each model that the previewed one reads, by its name.
    pub(super) files: BTreeMap<String, PathBuf>,
}

impl Past {
    /// The version `number`, of which nothing was read yet.
    pub(super) fn new(number: i64) -> Self {
        Self {
            number,
            files: BTreeMap::new(),
        }
    }

    /// `drafts`, whose fingerprints are of this version, among the other models of `read`: those
    /// they read are not computed.
    pub(super) fn among(&self, read: &ReadProject, drafts: Vec<ReadModel>) -> Vec<ReadModel> {
        let version = [format!("version {}", self.number)];
        let names: BTreeSet<String> = drafts.iter().map(|it| it.options.name.clone()).collect();
        let others = read.models.iter();
        let others = others.filter(|model| !names.contains(&model.options.name));
        let drafts = drafts.into_iter().map(|draft| salted(draft, &version));
        others.cloned().chain(drafts).collect()
    }

    /// That `table` was not there yet.
    pub(super) fn missing(&self, table: &str) -> Diagnostic {
        let message = text!("cycle-not-there-yet", table, version = self.number);
        Diagnostic::of_code(super::UNPREPARABLE, message)
    }
}

impl<'p> Preview<'p> {
    /// [`Self::upstream`] for a version of before: its tables, which nothing computes.
    pub(super) fn upstream_then(&mut self, drafts: &[ReadModel]) -> Result<Upstream<'p>, Stop> {
        let plan = self.plan(drafts.to_vec(), &BTreeSet::new())?;
        let inputs = run_inputs(&self.context, self.read, &plan, self.at.as_ref())?;
        self.loaded(&plan, &inputs)?;
        let read = drafts.iter().flat_map(|draft| &draft.inputs);
        let wanted = read
            .filter(|input| find_model(self.read, input).is_some())
            .cloned()
            .collect();
        let ports = &self.context.ports;
        if let Some(past) = &mut self.past {
            let store = stored::of_project(ports, self.context.database, self.read)?;
            let scratch = self.cycle.scratch();
            let (files, missing) = store.files_at(past.number, ports.env, &wanted, scratch)?;
            if !missing.is_empty() {
                let missing = missing.iter().map(|model| past.missing(model));
                return Err(Stop::Refused(missing.collect()));
            }
            past.files = files;
        }
        let left = Left {
            files: self
                .past
                .as_ref()
                .map(|past| past.files.clone())
                .unwrap_or_default(),
            ..Left::default()
        };
        let schemas = schemas(ports.files, &left)?;
        let plan = self.plan(Vec::new(), &BTreeSet::new())?;
        let found = work(&self.context, self.read, &plan, &inputs, schemas)?;
        Ok(Upstream {
            models: Vec::new(),
            found,
            inputs,
        })
    }
}
