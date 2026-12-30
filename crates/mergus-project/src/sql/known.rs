//! What the steps of a project may name: its tables (MG-REQ-0373), its parameters
//! (MG-REQ-0694, MG-REQ-0695) and its table macros.

use std::collections::BTreeSet;

use mergus_ports::SqlValue;
use serde_json::Value;

use crate::{
    Configuration, Effective, Layout, Macros, ModelOptions, PARTITION_BY, ParameterError,
    ParameterType, Parameters, RUN_PARAMETERS, closest_name,
};

/// The schema of the raw tables of sources and seeds (MG-REQ-0373.2).
const RAW: &str = "raw";

/// The tables a `.sql` model may read: the models of the project, and in schema `raw` the
/// tables of the declared sources, the `__changes` of each table of a source that keeps raw
/// (MG-REQ-0667), and the seeds (MG-REQ-0373). Every name is lowercase. With them, the
/// parameters every step may name, with the values of the configuration it was made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KnownTables {
    models: BTreeSet<String>,
    raw: BTreeSet<String>,
    parameters: Parameters,
    /// The paths of the models that have a period; `None` when their options are not known.
    periods: Option<BTreeSet<String>>,
    /// The table macros of the project.
    macros: BTreeSet<String>,
    /// Whether the macros of the project could not be read, so that a table function may be one.
    macros_unread: bool,
    /// The text of each file of macros.
    macro_texts: Vec<String>,
}

/// Where a step names a parameter.
pub(crate) struct ParameterPlace<'a> {
    /// The path of the model.
    pub(crate) path: &'a str,
    /// The name of the step.
    pub(crate) step: &'a str,
    pub(crate) line: usize,
    pub(crate) column: usize,
    /// What the language writes before the name: `$` in SQL.
    pub(crate) mark: &'static str,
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
            parameters: configuration.parameters.clone(),
            periods: None,
            macros: BTreeSet::new(),
            macros_unread: false,
            macro_texts: Vec::new(),
        }
    }

    /// The same names, knowing the options of each model: only an incremental model with
    /// `partition_by` may name `period_start` and `period_end` (MG-REQ-0694.1). Until then
    /// every model may.
    #[must_use]
    pub fn with_options(mut self, options: &[ModelOptions]) -> Self {
        let periods = options.iter().filter(|options| has_period(options));
        self.periods = Some(periods.map(|options| options.path.clone()).collect());
        self
    }

    /// The same names and the macros of `macros`, each table macro of which a `.sql` model may
    /// read as it reads a table (MG-REQ-0643).
    #[must_use]
    pub fn with_macros(mut self, macros: &Macros) -> Self {
        let tables = macros.macros.values().filter(|found| found.table);
        self.macros = tables.map(|found| found.name.clone()).collect();
        self.macro_texts = macros.texts();
        self
    }

    /// The same names, for a project whose macros have errors: a table function no model may
    /// call is not told from one of them, whose own error says enough.
    #[must_use]
    pub fn with_unread_macros(mut self) -> Self {
        self.macros_unread = true;
        self
    }

    /// No table, and the table macros `macros`, each of which another macro may call.
    pub(crate) fn of_macros(macros: BTreeSet<String>) -> Self {
        Self {
            macros,
            ..Self::default()
        }
    }

    /// The text of each file of macros of the project.
    pub(crate) fn macro_texts(&self) -> &[String] {
        &self.macro_texts
    }

    /// Whether `name`, in any case, is a table macro of the project, or may be one of those that
    /// could not be read.
    pub(crate) fn is_table_macro(&self, name: &str) -> bool {
        self.macros_unread || self.macros.contains(&name.to_lowercase())
    }

    /// Whether `name` is a parameter of the project or of a run.
    pub(crate) fn is_parameter(&self, name: &str) -> bool {
        self.parameters.get(name).is_some() || RUN_PARAMETERS.iter().any(|run| run.name == name)
    }

    /// The value of the project's parameter `name`, as a statement binds it.
    pub(crate) fn parameter_value(&self, name: &str) -> Option<&SqlValue> {
        self.parameters.get(name).map(|parameter| &parameter.sql)
    }

    /// The names of the parameters the model at `path` may use: those of a run, then the
    /// project's (MG-REQ-0694.1).
    pub(crate) fn parameters_of(&self, path: &str) -> Vec<&str> {
        let periods = self.periods.as_ref();
        let period = periods.is_none_or(|periods| periods.contains(path));
        let run = RUN_PARAMETERS.iter().filter(|run| period || !run.of_period);
        run.map(|run| run.name)
            .chain(self.parameters.iter().map(|(name, _)| name))
            .collect()
    }

    /// The type of the parameter `name`, named at `place`.
    ///
    /// # Errors
    ///
    /// Fails with [`ParameterError::Unknown`] when the model may not use it.
    pub(crate) fn parameter(
        &self,
        name: &str,
        place: &ParameterPlace<'_>,
    ) -> Result<ParameterType, Box<ParameterError>> {
        let usable = self.parameters_of(place.path);
        let run = RUN_PARAMETERS.iter().find(|run| run.name == name);
        let found = run.map(|run| run.data_type);
        let found = found.or_else(|| Some(self.parameters.get(name)?.data_type));
        if let Some(found) = found.filter(|_| usable.contains(&name)) {
            return Ok(found);
        }
        let written = |name: &str| format!("{}{name}", place.mark);
        Err(Box::new(ParameterError::Unknown {
            path: place.path.to_owned(),
            step: place.step.to_owned(),
            line: place.line,
            column: place.column,
            name: written(name),
            of_period: run.is_some(),
            suggestion: closest_name(&name.to_lowercase(), usable.iter().copied())
                .filter(|_| run.is_none())
                .map(written),
            usable: usable.into_iter().map(written).collect(),
        }))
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
    #[must_use]
    pub fn raw_tables(&self) -> &BTreeSet<String> {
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

/// Whether the model of `options` recomputes periods: it is incremental with `partition_by`
/// (MG-REQ-0652).
fn has_period(options: &ModelOptions) -> bool {
    let value = |name: &str| match options.options.get(name) {
        Some(Effective::Single(setting)) => setting.value.as_str(),
        _ => None,
    };
    value("refresh") == Some("incremental") && value(PARTITION_BY).is_some()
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
    use crate::{ConfigFile, Configuration, Layout, Parameters, Source};

    fn source(name: &str, value: serde_json::Value) -> Source {
        Source {
            name: name.to_owned(),
            file: ConfigFile {
                path: format!("code/sources/{name}.toml"),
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
            parameters: Parameters::default(),
            own_store: None,
            environment: None,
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
