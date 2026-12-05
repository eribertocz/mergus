//! The steps of stage 6 that Mergus builds from the project for a run (MG-REQ-0719.2): the
//! tests of the candidates, the schema gate on the `catalog_schema` described from them
//! (MG-REQ-0720.2), Menura's integrity checks on the committed version and the catalog
//! documents.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_adapter::VersionRef;
use mergus_catalog::{CatalogStore, PinnedTable, SchemaRelation, copy_hash};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_menura::{IntegrityChecks, IntegrityInputs, Menura};
use mergus_plan::{GateCheck, GateError};
use mergus_ports::{DatabaseConnection, DatabaseLocation, DuckLakeCatalog};
use mergus_quality::Gate;
use serde_json::Value;

use super::RunPublication;
use super::candidate::{self, Rows};
use super::documents::{self, Schema};
use super::gold::GOLD_ALIAS;
use super::quality;
use super::tables::Tables;
use crate::{
    CheckEvent, CheckResult, CheckSession, Documents, Integrity, OmittedCheck, PublicationChecks,
    PublishedSchema, ReadProject, SchemaChange, StepFailure, pin_sources, run_checks, schema_gate,
};

/// The file the `catalog_schema` of the committed version is written to for Menura, in the
/// scratch directory.
const SCHEMA_FILE: &str = "catalog_schema.json";

/// The file the candidate `catalog_schema` is written to for the schema gate, in the scratch
/// directory.
const CANDIDATE_FILE: &str = "candidate_catalog_schema.json";

/// The file the published `catalog_schema` is written to for the schema gate, in the scratch
/// directory.
const PUBLISHED_FILE: &str = "published_catalog_schema.json";

/// One gold table as the `catalog_schema` describes it.
struct Relation<'t> {
    /// Its logical name, the relation's `source`.
    name: &'t str,
    /// Its table in the gold catalog.
    physical: &'t str,
    /// The columns a blocking `not_null` test names.
    not_null: BTreeSet<String>,
    /// The rows of its candidate, when this run writes it.
    rows: Option<&'t Rows>,
}

/// The field of `integrity_checks` the manifest copies (MG-REQ-0214).
const MODEL_HASH: &str = "model_hash";

/// The publication checks of one run.
pub(super) struct ProjectChecks<'a> {
    ports: &'a RunPublication<'a>,
    read: &'a ReadProject,
    tables: &'a Tables,
    lake: &'a DuckLakeCatalog,
    model: &'a Path,
    catalog: &'a CatalogStore<'a>,
    previous: Option<MergusManifest>,
    schema: Option<Schema>,
    model_hash: String,
    results: Vec<CheckResult>,
    omitted: Vec<OmittedCheck>,
}

impl<'a> ProjectChecks<'a> {
    /// The checks of the run of `read`, publishing `tables` to the gold catalog `lake` with
    /// the Ossie `model`.
    pub(super) fn new(
        ports: &'a RunPublication<'a>,
        read: &'a ReadProject,
        tables: &'a Tables,
        lake: &'a DuckLakeCatalog,
        model: &'a Path,
        catalog: &'a CatalogStore<'a>,
        previous: Option<MergusManifest>,
    ) -> Self {
        Self {
            ports,
            read,
            tables,
            lake,
            model,
            catalog,
            previous,
            schema: None,
            model_hash: String::new(),
            results: Vec::new(),
            omitted: Vec::new(),
        }
    }

    /// The integrity checks that could not run.
    pub(super) fn into_omitted(self) -> Vec<OmittedCheck> {
        self.omitted
    }

    /// A DuckDB session where the gold catalog is attached.
    fn gold_session(&self) -> Result<Box<dyn DatabaseConnection>, StepFailure> {
        let mut connection = self
            .ports
            .database
            .connect(&DatabaseLocation::InMemory)
            .map_err(|error| failure(GOLD_ALIAS, error.to_string()))?;
        connection
            .attach_ducklake(self.lake)
            .map_err(|error| failure(GOLD_ALIAS, error.to_string()))?;
        Ok(connection)
    }

    /// Every gold table, planned then kept, as the `catalog_schema` describes it.
    fn relations(&self) -> Result<Vec<Relation<'_>>, StepFailure> {
        let mut relations = Vec::new();
        for table in &self.tables.planned {
            let entries = quality::checks(self.ports.parser, self.read, &table.model)
                .map_err(|message| failure(&table.model, message))?;
            let columns = table.rows.as_ref().map(Rows::columns);
            relations.push(Relation {
                name: &table.name,
                physical: &table.name,
                not_null: quality::not_null(&entries, &columns.unwrap_or_default()),
                rows: table.rows.as_ref(),
            });
        }
        for table in &self.tables.kept {
            relations.push(Relation {
                name: &table.name,
                physical: &table.physical,
                not_null: BTreeSet::new(),
                rows: None,
            });
        }
        Ok(relations)
    }

    /// The `catalog_schema` of the gold tables at `version`.
    fn build_schema(
        &self,
        connection: &mut dyn DatabaseConnection,
        version: &VersionRef,
    ) -> Result<Schema, StepFailure> {
        let mut described = Vec::new();
        for relation in self.relations()? {
            let columns = documents::gold_columns(connection, relation.physical, Some(version))
                .map_err(|message| failure("catalog_schema", message))?;
            described.push(SchemaRelation {
                source: relation.name.to_owned(),
                columns,
                not_null: relation.not_null,
            });
        }
        self.assemble(connection, version.as_str(), &described)
    }

    /// The `catalog_schema` the candidates would produce, before anything is committed
    /// (MG-REQ-0720.2): each written table described from its candidate, each other table
    /// from the latest version of gold. Its snapshot is the run, as no version exists yet.
    fn candidate_schema(&self) -> Result<Schema, StepFailure> {
        let schema_failure = |message: String| failure("catalog_schema", message);
        let mut candidates = self
            .ports
            .database
            .connect(&DatabaseLocation::InMemory)
            .map_err(|error| schema_failure(error.to_string()))?;
        let mut gold: Option<Box<dyn DatabaseConnection>> = None;
        let mut described = Vec::new();
        for relation in self.relations()? {
            let columns = if let Some(rows) = relation.rows {
                candidate::load(candidates.as_mut(), relation.name, rows)
                    .map_err(|error| failure(relation.name, error.to_string()))?;
                documents::local_columns(candidates.as_mut(), relation.name)
            } else {
                let connection = match &mut gold {
                    Some(connection) => connection,
                    None => gold.insert(self.gold_session()?),
                };
                documents::gold_columns(connection.as_mut(), relation.physical, None)
            };
            described.push(SchemaRelation {
                source: relation.name.to_owned(),
                columns: columns.map_err(schema_failure)?,
                not_null: relation.not_null,
            });
        }
        self.assemble(candidates.as_mut(), self.ports.run_id, &described)
    }

    /// The `catalog_schema` `snapshot` of `described`, the previous one when its structure is
    /// the same.
    fn assemble(
        &self,
        connection: &mut dyn DatabaseConnection,
        snapshot: &str,
        described: &[SchemaRelation],
    ) -> Result<Schema, StepFailure> {
        let previous = documents::previous_schema(self.catalog, self.previous.as_ref());
        documents::schema(
            connection,
            self.ports.environment,
            snapshot,
            described,
            previous,
        )
        .map_err(|message| failure("catalog_schema", message))
    }

    /// Writes `document` to the file `name` of the scratch directory and returns its path.
    fn scratch_file(
        &self,
        name: &str,
        document: &Value,
    ) -> Result<std::path::PathBuf, StepFailure> {
        let path = self.ports.scratch.join(name);
        let bytes = mergus_contracts::canonical_json(document).into_bytes();
        self.ports
            .files
            .create_dir_all(self.ports.scratch)
            .and_then(|()| self.ports.files.write(&path, &bytes))
            .map_err(|error| failure(name, error.to_string()))?;
        Ok(path)
    }

    /// Runs `menura integrity-checks` on the model and `schema`.
    fn generate(&self, schema: &Schema) -> Result<IntegrityChecks, StepFailure> {
        let path = self.scratch_file(SCHEMA_FILE, &schema.document)?;
        let schema_id = format!("{}@{}", schema.id.origin, schema.id.snapshot);
        let inputs = IntegrityInputs {
            model: self.model,
            catalog_schema: &path,
            model_hash: "",
            schema_document_id: &schema_id,
        };
        Menura::new(self.ports.process, self.ports.environment_variables)
            .integrity_checks(None, &inputs)
            .map_err(|error| StepFailure {
                name: "integrity_checks".to_owned(),
                code: Some(error.code()),
                message: error.to_string(),
            })
    }

    /// Every gold table, readable at `version` by its logical name.
    fn pinned(&self, version: &VersionRef) -> Vec<PinnedTable> {
        let planned = self.tables.planned.iter().map(|t| (&t.name, &t.name));
        let kept = self.tables.kept.iter().map(|t| (&t.name, &t.physical));
        planned
            .chain(kept)
            .map(|(name, physical)| PinnedTable {
                name: name.clone(),
                location: self.lake.data_path.clone(),
                table: physical.clone(),
                version: version.clone(),
            })
            .collect()
    }
}

impl PublicationChecks for ProjectChecks<'_> {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        let nanos = self.ports.clock.now().unix_nanos();
        let run_time = i64::try_from(nanos.div_euclid(1_000)).unwrap_or(i64::MAX);
        quality::run_tests(
            self.ports.database,
            self.ports.parser,
            self.read,
            self.tables,
            run_time,
        )
    }

    fn check_schema(&mut self) -> Result<Vec<GateError>, StepFailure> {
        let candidate = self.candidate_schema()?;
        let candidate_path = self.scratch_file(CANDIDATE_FILE, &candidate.document)?;
        let previous = documents::previous_schema(self.catalog, self.previous.as_ref());
        let published_path = match (&candidate.bytes, previous) {
            (Some(_), Some((_, document))) => Some(self.scratch_file(PUBLISHED_FILE, &document)?),
            _ => None,
        };
        let published = match (&candidate.bytes, &published_path) {
            (None, _) => PublishedSchema::Same,
            (Some(_), None) => PublishedSchema::None,
            (Some(_), Some(path)) => PublishedSchema::Different(path),
        };
        let change = SchemaChange {
            model: self.model,
            candidate: &candidate_path,
            candidate_document: &candidate.document,
            published,
        };
        let menura = Menura::new(self.ports.process, self.ports.environment_variables);
        match schema_gate(&menura, &change) {
            Ok(GateCheck::Checked(errors)) => Ok(errors),
            Ok(GateCheck::NotApplicable { .. } | GateCheck::InStage6) => Err(failure(
                "schema_gate",
                "internal error: the schema gate was not checked".to_owned(),
            )),
            Err(error) => Err(StepFailure {
                name: "schema_gate".to_owned(),
                code: Some(error.code()),
                message: error.to_string(),
            }),
        }
    }

    fn check_integrity(&mut self, version: &VersionRef) -> Result<Integrity, StepFailure> {
        let mut connection = self.gold_session()?;
        let schema = self.build_schema(connection.as_mut(), version)?;
        let generated = self.generate(&schema)?;
        self.model_hash = copy_hash(&generated.document, MODEL_HASH)
            .map_err(|error| failure("integrity_checks", error.to_string()))?;
        let checks = generated
            .checks()
            .map_err(|error| failure("integrity_checks", error.to_string()))?;
        pin_sources(connection.as_mut(), GOLD_ALIAS, &self.pinned(version))
            .map_err(|error| failure(GOLD_ALIAS, error.to_string()))?;
        let mut session = CheckSession {
            connection: connection.as_mut(),
            clock: self.ports.clock,
            cancel: self.ports.cancel,
        };
        let integrity = run_checks(&mut session, &checks, &mut |_: CheckEvent<'_>| {})?;
        self.results.clone_from(&integrity.results);
        self.omitted.clone_from(&integrity.omitted);
        self.schema = Some(schema);
        Ok(integrity)
    }

    fn build_summaries(&mut self, _version: &VersionRef) -> Result<(), StepFailure> {
        Ok(())
    }

    fn version_exists(&mut self, _table: &Table) -> Result<bool, StepFailure> {
        Ok(true)
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        let schema = self
            .schema
            .as_ref()
            .ok_or_else(|| failure("catalog_schema", "internal error: no schema".to_owned()))?;
        let (state_id, state) = documents::state(
            self.ports.environment,
            version,
            &schema.id,
            tables,
            &self.results,
        )
        .map_err(|message| failure("catalog_state", message))?;
        Ok(Documents {
            schema_document_id: schema.id.clone(),
            schema: schema.bytes.clone(),
            state_document_id: state_id,
            state,
            model_hash: self.model_hash.clone(),
        })
    }
}

/// A failure of stage 6 that names `name` and has no code of its own.
fn failure(name: &str, message: String) -> StepFailure {
    StepFailure {
        name: name.to_owned(),
        code: None,
        message,
    }
}
