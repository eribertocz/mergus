//! The tables a `.sql` model may read (MG-REQ-0373).

use std::collections::BTreeSet;

use serde_json::Value;

use crate::{Configuration, Layout};

/// The schema of the raw tables of sources and seeds (MG-REQ-0373.2).
const RAW: &str = "raw";

/// The tables a `.sql` model may read: the models of the project, and in schema `raw` the
/// tables of the declared sources, the `__changes` of each table of a source that keeps raw
/// (MG-REQ-0667), and the seeds (MG-REQ-0373). Every name is lowercase.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownTables {
    models: BTreeSet<String>,
    raw: BTreeSet<String>,
}

impl KnownTables {
    /// Returns the tables of the models of `layout`, of the `[tables.<table>]` of each
    /// source of `configuration`, with their `__changes` unless the source sets
    /// `raw = false`, and of the `[seeds.<name>]` of its `project.toml`.
    #[must_use]
    pub fn new(layout: &Layout, configuration: &Configuration) -> Self {
        let mut raw = BTreeSet::new();
        for source in &configuration.sources {
            let keeps_raw = source.file.value.get("raw").and_then(Value::as_bool) != Some(false);
            for table in keys(&source.file.value, "tables") {
                let current = format!("{}__{table}", source.name).to_lowercase();
                if keeps_raw {
                    raw.insert(format!("{current}__changes"));
                }
                raw.insert(current);
            }
        }
        for seed in keys(&configuration.project.value, "seeds") {
            raw.insert(format!("seed__{seed}").to_lowercase());
        }
        Self {
            models: layout
                .models
                .iter()
                .map(|model| model.name.to_lowercase())
                .collect(),
            raw,
        }
    }

    /// Returns whether the reference `schema.table` (`schema` empty when the reference has
    /// none) resolves, compared without case. A reference with a catalog never resolves.
    #[must_use]
    pub fn resolves(&self, catalog: &str, schema: &str, table: &str) -> bool {
        self.resolve(catalog, schema, table).is_some()
    }

    /// Returns the table that the reference `schema.table` names, lowercase: a model bare, a
    /// raw table or a seed as `raw.<table>`. Without a schema a model comes before a raw table
    /// or a seed (MG-REQ-0676.1).
    #[must_use]
    pub fn resolve(&self, catalog: &str, schema: &str, table: &str) -> Option<String> {
        let table = table.to_lowercase();
        match (catalog.is_empty(), schema.to_lowercase().as_str()) {
            (true, "") if self.models.contains(&table) => Some(table),
            (true, "" | RAW) if self.raw.contains(&table) => Some(format!("{RAW}.{table}")),
            _ => None,
        }
    }

    /// Whether a model, a raw table or a seed is named `name`, lowercase (MG-REQ-0672.1).
    pub(crate) fn names_a_table(&self, name: &str) -> bool {
        self.models.contains(name) || self.raw.contains(name)
    }

    /// The models, lowercase, sorted.
    pub(crate) fn models(&self) -> &BTreeSet<String> {
        &self.models
    }

    /// The raw tables of sources and seeds without their schema, lowercase, sorted.
    pub(crate) fn raw_tables(&self) -> &BTreeSet<String> {
        &self.raw
    }

    /// Every known table as code names it without a schema, and with `qualified` the raw
    /// tables and the seeds as `raw.<table>` too (MG-REQ-0676.1).
    pub(crate) fn names(&self, qualified: bool) -> impl Iterator<Item = String> + '_ {
        let raw = self.raw.iter().filter(move |_| qualified);
        self.models
            .iter()
            .chain(&self.raw)
            .cloned()
            .chain(raw.map(|table| format!("{RAW}.{table}")))
    }
}

/// The keys of the table `key` of the configuration `value`, when it is one.
fn keys<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a String> {
    value
        .get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(serde_json::Map::keys)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::KnownTables;
    use crate::{ConfigFile, Configuration, Layout, Source};

    fn source(name: &str, value: serde_json::Value) -> Source {
        Source {
            name: name.to_owned(),
            file: ConfigFile {
                path: format!("sources/{name}.toml"),
                canonical: value.to_string(),
                value,
            },
        }
    }

    #[test]
    fn mg_req_0667_changes_known_only_for_sources_that_keep_raw() {
        let configuration = Configuration {
            sources: vec![
                source("erp", json!({ "tables": { "sales": {} } })),
                source("crm", json!({ "raw": false, "tables": { "leads": {} } })),
            ],
            project: source("project", json!({})).file,
        };
        let known = KnownTables::new(&Layout::default(), &configuration);
        assert!(known.resolves("", "raw", "erp__sales"));
        assert!(known.resolves("", "RAW", "ERP__SALES__CHANGES"));
        assert!(known.resolves("", "raw", "crm__leads"));
        assert!(!known.resolves("", "raw", "crm__leads__changes"));
        assert_eq!(
            known.resolve("", "", "ERP__sales"),
            Some("raw.erp__sales".to_owned())
        );
        assert_eq!(known.resolve("raw", "", "erp__sales"), None);
    }
}
