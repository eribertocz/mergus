//! The names of the inputs of a column lineage: those of the project, which a raw table or a
//! seed that a model names without its schema does not have.

use crate::{ColumnLineage, InputColumn, LineageEntry};

impl ColumnLineage {
    /// This lineage with each input as `inputs`, the resolved references of the model, names
    /// it: a raw table or a seed that the model names without its schema is `raw.<table>`
    /// (MG-REQ-0676.1).
    #[must_use]
    pub fn qualified(self, inputs: &[String]) -> Self {
        let Self::Resolved(entries) = self else {
            return self;
        };
        let named = |input: String| {
            let raw = format!("raw.{input}");
            if !inputs.contains(&input) && inputs.contains(&raw) {
                raw
            } else {
                input
            }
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
