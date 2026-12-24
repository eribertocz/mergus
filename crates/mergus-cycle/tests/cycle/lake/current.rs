//! What an environment has published: its manifest, its tables and their documents.

use mergus_catalog::{CatalogStore, DocumentKind};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use serde_json::Value;

use super::{Lake, OWN, published};

impl Lake {
    /// The catalog that `environment` publishes to.
    pub(super) fn catalog(&self, environment: &str) -> CatalogStore<'_> {
        let gold = if environment == OWN {
            &self.own
        } else {
            &self.gold
        };
        CatalogStore::local(&self.files, gold)
    }

    /// The current manifest of `environment`.
    pub(super) fn manifest(&self, environment: &str) -> MergusManifest {
        let catalog = self.catalog(environment);
        let id = catalog.latest(environment).unwrap().expect("a manifest");
        serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap()
    }

    /// The names, sorted, of the tables of the current manifest of `environment`.
    pub(super) fn names(&self, environment: &str) -> Vec<String> {
        let tables = self.manifest(environment).tables.into_iter();
        let mut names: Vec<String> = tables.map(|table| table.name).collect();
        names.sort_unstable();
        names
    }

    /// The entry of `gold.sales.<model>` in the current manifest of `environment`.
    pub(super) fn entry(&self, environment: &str, model: &str) -> Table {
        let name = published(model);
        let mut tables = self.manifest(environment).tables.into_iter();
        tables.find(|table| table.name == name).unwrap()
    }

    /// The relation of `gold.sales.<model>` in the document of `kind` of the current manifest of
    /// `environment`.
    pub(super) fn relation(&self, environment: &str, kind: DocumentKind, model: &str) -> Value {
        let manifest = self.manifest(environment);
        let id = match kind {
            DocumentKind::State => &manifest.state_document_id,
            DocumentKind::Schema => &manifest.schema_document_id,
        };
        let bytes = self.catalog(environment).read_document(kind, id).unwrap();
        let document: Value = serde_json::from_slice(&bytes).unwrap();
        let mut relations = document["relations"].as_array().unwrap().iter();
        let found = relations.find(|it| it["source"] == published(model).as_str());
        found.unwrap_or_else(|| panic!("{document}")).clone()
    }

    /// The columns of `gold.sales.<model>` that the `catalog_schema` of `environment` declares
    /// never null.
    pub(super) fn never_null(&self, environment: &str, model: &str) -> Vec<String> {
        let relation = self.relation(environment, DocumentKind::Schema, model);
        let columns = relation["columns"].as_array().unwrap().iter();
        columns
            .filter(|column| column["nullable"] == false)
            .map(|column| column["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The periods of `gold.sales.<model>` in the `catalog_state` of `environment`, each with its
    /// token.
    pub(super) fn periods(&self, environment: &str, model: &str) -> Vec<(String, String)> {
        let relation = self.relation(environment, DocumentKind::State, model);
        let versions = relation["partitions"]["versions"].as_array().unwrap();
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let of = |it: &Value| (text(&it["period"]), text(&it["version"]["snapshot"]));
        versions.iter().map(of).collect()
    }
}
