//! The names of the inputs of a column lineage: those of the project, which a raw table or a
//! seed that a model names without its schema does not have.

use std::collections::BTreeMap;

use mergus_project::comparable;

use crate::{ColumnLineage, InputColumn, LineageEntry};

impl ColumnLineage {
    /// This lineage with the table of each input, that `inputs` gives by its local name, instead
    /// of the local name (MG-REQ-0388.1).
    #[must_use]
    pub fn qualified(self, inputs: &BTreeMap<String, String>) -> Self {
        let Self::Resolved(entries) = self else {
            return self;
        };
        let named = |input: String| {
            let local = comparable(&input);
            let mut read = inputs.iter();
            let found = read.find(|(name, _)| comparable(name) == local);
            found.map_or(input, |(_, table)| table.clone())
        };
        let entries = entries.into_iter().map(|entry| match entry {
            LineageEntry::Column { name, sources } => LineageEntry::Column {
                name,
                sources: sources
                    .into_iter()
                    .map(|source| InputColumn {
                        input: named(source.input),
                        column: source.column,
                    })
                    .collect(),
            },
            LineageEntry::Star { input, except } => LineageEntry::Star {
                input: named(input),
                except,
            },
        });
        Self::Resolved(entries.collect())
    }
}
