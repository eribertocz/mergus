//! The steps of stage 6 that Mergus builds from the project for a run (MG-REQ-0719.2): the
//! tests of the candidates, the schema gate on the `catalog_schema` described from them
//! (MG-REQ-0720.2), Menura's integrity checks on the committed version and the catalog
//! documents.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mergus_adapter::VersionRef;
use mergus_catalog::{CatalogStore, DocumentId, SchemaRelation, copy_hash};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_menura::{Check, IntegrityChecks, IntegrityInputs, Menura};
use mergus_plan::{GateError, StepFailure};
use mergus_ports::{DatabaseConnection, PortError};
use mergus_project::ReadProject;
use mergus_quality::Gate;
use serde_json::Value;

use super::candidate::Rows;
use super::documents::{self, Schema};
use super::gold::{GOLD_ALIAS, GoldLake};
use super::outputs::Outputs;
use super::place::{PROD_ALIAS, Place};
use super::quality;
use super::record::QualityRecord;
use super::tables::Tables;
use super::{INTERNAL, JudgedResults, MENURA, RunPublication, failure};
use crate::{
    CheckEvent, CheckSession, Documents, GOLD_STORAGE, Integrity, OmitCause, ProjectPii,
    PublicationChecks, Summaries, SummaryPlan, SummaryRows, Verified, pin_sources, prod_catalog,
    run_checks,
};

/// The file the `catalog_schema` of the committed version is written to for Menura, in the
/// scratch directory.
const SCHEMA_FILE: &str = "catalog_schema.json";

/// One gold table as the `catalog_schema` describes it.
pub(super) struct Relation<'t> {
    /// Its logical name, the relation's `source`.
    pub(super) name: &'t str,
    /// Where it is read.
    pub(super) place: Place<'t>,
    /// The columns a blocking `not_null` test names.
    pub(super) not_null: BTreeSet<String>,
    /// The rows of its candidate, when this run writes it.
    pub(super) rows: Option<&'t Rows>,
}

/// The field of `integrity_checks` the manifest copies (MG-REQ-0214).
const MODEL_HASH: &str = "model_hash";

/// The publication checks of one run. They hold no state between steps: what step 3 found
/// is the value it returns.
pub(super) struct ProjectChecks<'a> {
    pub(super) ports: &'a RunPublication<'a>,
    pub(super) read: &'a ReadProject,
    pub(super) tables: &'a Tables,
    pub(super) gold: &'a GoldLake,
    /// The Ossie model given to Menura; `None` for a project without metrics (MG-REQ-0751).
    pub(super) model: Option<&'a Path>,
    pub(super) catalog: &'a CatalogStore<'a>,
    pub(super) previous: Option<&'a MergusManifest>,
    /// The PII labels of the project's tables, which the samples of failing rows follow
    /// (MG-REQ-0815.4) and which keep the bounds of a labelled column out of its profile
    /// (MG-REQ-0818.3).
    pub(super) labels: Option<&'a ProjectPii>,
}

impl<'a> ProjectChecks<'a> {
    /// The checks of the run of `read`, publishing `tables` to `gold` with the Ossie
    /// `model`.
    pub(super) fn new(
        ports: &'a RunPublication<'a>,
        read: &'a ReadProject,
        tables: &'a Tables,
        gold: &'a GoldLake,
        model: Option<&'a Path>,
        catalog: &'a CatalogStore<'a>,
        previous: Option<&'a MergusManifest>,
    ) -> Self {
        Self {
            ports,
            read,
            tables,
            gold,
            model,
            catalog,
            previous,
            labels: None,
        }
    }

    /// A failure of the gold storage, asked to `operation` for `name` (MG-REQ-0905.1).
    pub(super) fn storage(&self, name: &str, operation: &str, message: &str) -> StepFailure {
        let location = &self.gold.location;
        failure(
            name,
            GOLD_STORAGE,
            format!("the gold `{location}` cannot {operation}: {message}"),
        )
    }

    /// Every gold table as the `catalog_schema` describes it, by name. One this run does not
    /// write keeps the nullability it has in the current `catalog_schema`, or, when its entry is
    /// `prod`'s, in the one of `prod` (MG-REQ-0216.3).
    pub(super) fn relations(&self) -> Result<Vec<Relation<'_>>, StepFailure> {
        let current = documents::previous_schema(self.catalog, self.previous);
        let never_null = |schema: &Option<(DocumentId, Value)>, name: &str| {
            let document = schema.as_ref().map(|(_, document)| document);
            document.map_or_else(BTreeSet::new, |it| documents::never_null(it, name))
        };
        let of_prod = self.prod_schema();
        let mut relations = Vec::new();
        for table in &self.tables.planned {
            let not_null = match &table.rows {
                Some(rows) => {
                    let entries = quality::checks(self.ports.parser, self.read, &table.model)
                        .map_err(|message| failure(&table.model, INTERNAL, message))?;
                    quality::not_null(&entries, &rows.columns())
                }
                None if table.copied || table.reused => never_null(&of_prod, &table.name),
                None => never_null(&current, &table.name),
            };
            relations.push(Relation {
                name: &table.name,
                place: table.place(),
                not_null,
                rows: table.rows.as_ref(),
            });
        }
        relations.extend(self.tables.kept.iter().map(|table| Relation {
            name: &table.name,
            place: Place::own(&table.physical),
            not_null: never_null(&current, &table.name),
            rows: None,
        }));
        relations.sort_by(|left, right| left.name.cmp(right.name));
        Ok(relations)
    }

    /// The `catalog_schema` of the `prod` manifest whose entries this run copies, when it
    /// copies one.
    fn prod_schema(&self) -> Option<(DocumentId, Value)> {
        let mut planned = self.tables.planned.iter();
        planned.find(|table| table.copied || table.reused)?;
        let every = self.ports.every?;
        let catalog = prod_catalog(self.ports.files, &self.read.root, every)?;
        documents::previous_schema(&catalog, self.ports.prod)
    }

    /// The `catalog_schema` of the gold tables at `version`, and of the summaries `extra`
    /// built for the first time, each described as the committed table holds it
    /// (MG-REQ-0237.7).
    pub(super) fn build_schema(
        &self,
        connection: &mut dyn DatabaseConnection,
        version: &VersionRef,
        extra: &[&str],
    ) -> Result<Schema, StepFailure> {
        let mut described = Vec::new();
        let relations = self.relations()?;
        let summaries = extra
            .iter()
            .filter(|name| !relations.iter().any(|relation| relation.name == **name));
        let summaries: Vec<(&str, Place<'_>, BTreeSet<String>)> = summaries
            .map(|name| (*name, Place::own(name), BTreeSet::new()))
            .collect();
        let all = relations
            .into_iter()
            .map(|relation| (relation.name, relation.place, relation.not_null))
            .chain(summaries);
        let mut all: Vec<(&str, Place<'_>, BTreeSet<String>)> = all.collect();
        all.sort_by_key(|(name, ..)| *name);
        for (name, place, not_null) in all {
            let columns = documents::gold_columns(connection, place, Some(version))
                .map_err(|message| self.storage("catalog_schema", "be described", &message))?;
            described.push(SchemaRelation {
                source: name.to_owned(),
                columns,
                not_null,
            });
        }
        self.assemble(connection, version.as_str(), &described)
    }

    /// The `catalog_schema` `snapshot` of `described`, the previous one when its structure is
    /// the same.
    pub(super) fn assemble(
        &self,
        connection: &mut dyn DatabaseConnection,
        snapshot: &str,
        described: &[SchemaRelation],
    ) -> Result<Schema, StepFailure> {
        let previous = documents::previous_schema(self.catalog, self.previous);
        documents::schema(
            connection,
            self.ports.environment,
            snapshot,
            described,
            previous,
        )
        .map_err(|message| self.storage("catalog_schema", "be described", &message))
    }

    /// Writes `document` to the file `name` of the scratch directory and returns its path.
    pub(super) fn scratch_file(
        &self,
        name: &str,
        document: &Value,
    ) -> Result<PathBuf, StepFailure> {
        let path = self.ports.scratch.join(name);
        let bytes = mergus_contracts::canonical_json(document).into_bytes();
        self.ports
            .files
            .create_dir_all(self.ports.scratch)
            .and_then(|()| self.ports.files.write(&path, &bytes))
            .map_err(|error| {
                let operation = format!("write the scratch file `{}`", path.display());
                self.storage(name, &operation, &error.to_string())
            })?;
        Ok(path)
    }

    /// The Menura of this publication.
    pub(super) fn menura(&self) -> Menura<'_> {
        let ports = self.ports;
        Menura::new(ports.process, ports.environment_variables)
    }

    /// Runs `menura integrity-checks` on `model` and `schema`.
    fn generate(&self, model: &Path, schema: &Schema) -> Result<IntegrityChecks, StepFailure> {
        let path = self.scratch_file(SCHEMA_FILE, &schema.document)?;
        let schema_id = format!("{}@{}", schema.id.origin, schema.id.snapshot);
        let inputs = IntegrityInputs {
            model,
            catalog_schema: &path,
            model_hash: "",
            schema_document_id: &schema_id,
        };
        self.menura()
            .integrity_checks(None, &inputs)
            .map_err(|error| StepFailure {
                name: "integrity_checks".to_owned(),
                code: Some(error.code()),
                message: error.to_string(),
            })
    }

    /// Makes every gold table, and the summary `extra`, readable on `connection` by its logical
    /// name at the version the manifest pins it at when it publishes `version`
    /// (MG-REQ-0234.3).
    pub(super) fn pin(
        &self,
        connection: &mut dyn DatabaseConnection,
        version: &VersionRef,
        extra: Option<&str>,
    ) -> Result<(), PortError> {
        let mut places = self.tables.places();
        if let Some(name) = extra {
            places.entry(name).or_insert_with(|| Place::own(name));
        }
        let (own, of_prod) = places
            .into_iter()
            .map(|(name, place)| place.table(name, version))
            .partition::<Vec<_>, _>(|table| table.location == GOLD_ALIAS);
        pin_sources(connection, GOLD_ALIAS, &own)?;
        pin_sources(connection, PROD_ALIAS, &of_prod)
    }
}

impl ProjectChecks<'_> {
    /// Deletes the result in work of each model whose blocking test failed in `gate`, which is
    /// never an available one, and records that those of the others passed (MG-REQ-0803.3).
    fn judge(&self, gate: &Gate) -> Result<(), StepFailure> {
        let tables = self.tables.planned.iter();
        // The results of the tables of `prod` it reuses are not those of this run.
        let own = tables.filter(|table| !table.copied && !table.reused);
        let (failed, passed): (Vec<_>, Vec<_>) =
            own.partition(|table| gate.failures().any(|failed| failed.model == table.model));
        let judged = JudgedResults {
            passed: passed
                .iter()
                .map(|table| (table.fingerprint.as_str(), table.model.as_str()))
                .collect(),
            failed: failed.iter().map(|table| &table.fingerprint).collect(),
        };
        (self.ports.judge)(&judged).map_err(|message| failure("tests", INTERNAL, message))
    }
}

/// What step 3 gives for a project without metrics, whose `catalog_schema` is `schema`: nothing
/// was checked (MG-REQ-0751.1).
fn unverified(schema: Schema) -> Verified {
    Verified {
        integrity: Integrity::default(),
        schema_document_id: schema.id,
        schema: schema.bytes,
        model_hash: None,
        summary_checks: Vec::new(),
        summaries: Summaries::default(),
    }
}

impl PublicationChecks for ProjectChecks<'_> {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        let outputs = Outputs {
            recorder: self.ports.quality,
            labels: self.labels,
            pii_key: self.ports.pii_key,
            sample: super::outputs::sample(self.read),
            run_time: super::outputs::run_time(self.ports.clock),
        };
        let gate = quality::run_tests(
            self.ports.database,
            self.ports.parser,
            self.read,
            self.tables,
            &outputs,
            (self.ports.cancel, &(self.ports.files, self.ports.named)),
        )?;
        self.judge(&gate)?;
        Ok(gate)
    }

    fn check_schema(&mut self) -> Result<Vec<GateError>, StepFailure> {
        self.blocking_schema_errors()
    }

    fn unchanged_since(
        &mut self,
        physical: &str,
        since: &VersionRef,
        version: &VersionRef,
    ) -> Result<bool, StepFailure> {
        let mut connection = self.gold.session.connection();
        super::unchanged::unchanged(connection.as_mut(), physical, since, version)
            .map_err(|message| self.storage(physical, "be read", &message))
    }

    fn check_integrity(&mut self, version: &VersionRef) -> Result<Verified, StepFailure> {
        let mut connection = self.gold.session.connection();
        let schema = self.build_schema(connection.as_mut(), version, &[])?;
        let Some(model) = self.model else {
            return Ok(unverified(schema));
        };
        let generated = self.generate(model, &schema)?;
        let unreadable = |error: String| {
            let message =
                format!("the output of `menura integrity-checks` cannot be read: {error}");
            failure("integrity_checks", MENURA, message)
        };
        let model_hash = copy_hash(&generated.document, MODEL_HASH)
            .map_err(|error| unreadable(error.to_string()))?;
        let checks = generated
            .checks()
            .map_err(|error| unreadable(error.to_string()))?;
        self.pin(connection.as_mut(), version, None)
            .map_err(|error| self.storage("gold", "pin the versions", &error.to_string()))?;
        let mut session = CheckSession {
            connection: connection.as_mut(),
            clock: self.ports.clock,
            cancel: self.ports.cancel,
        };
        let recorder = self.ports.quality;
        let mut unrecorded = None;
        let integrity = run_checks(&mut session, &checks, &mut |event: CheckEvent<'_>| {
            if let (CheckEvent::Result(result), None) = (event, &unrecorded) {
                unrecorded = recorder.record(QualityRecord::Integrity(result)).err();
            }
        })?;
        if let Some(message) = unrecorded {
            let message = format!("a quality output cannot be recorded: {message}");
            return Err(failure("integrity_checks", INTERNAL, message));
        }
        Ok(Verified {
            integrity,
            schema_document_id: schema.id,
            schema: schema.bytes,
            model_hash: Some(model_hash),
            summary_checks: checks.into_iter().filter(Check::is_summary).collect(),
            summaries: Summaries::default(),
        })
    }

    fn plan_summaries(
        &mut self,
        version: &VersionRef,
        verified: &Verified,
        written: &BTreeSet<String>,
    ) -> Result<Vec<SummaryPlan>, StepFailure> {
        self.summary_plans(version, &verified.summary_checks, written)
    }

    fn build_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<SummaryRows, OmitCause>, StepFailure> {
        self.run_build(version, plan)
    }

    fn check_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<i64, OmitCause>, StepFailure> {
        self.run_summary_check(version, plan)
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        verified: &Verified,
        tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        self.catalog_documents(version, verified, tables)
    }
}

#[cfg(test)]
#[path = "checks_tests.rs"]
mod tests;
