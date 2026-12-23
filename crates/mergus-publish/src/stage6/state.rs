//! Step 6 of stage 6 for a run: the catalog documents, with the `partitions` of each
//! partitioned gold relation (MG-REQ-0218.3) and the `aggregate_build` of each summary
//! (MG-REQ-0237.8); a withdrawn summary is left out of the state (MG-REQ-0237.10).

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::VersionRef;
use mergus_catalog::Partitioning;
use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_plan::StepFailure;

use super::checks::ProjectChecks;
use super::documents::{self, StateParts, SummaryBuild};
use super::partitions::{Partitioned, partition_by, partitioning};
use super::summaries::PreviousState;
use super::{INTERNAL, failure};
use crate::{Documents, Verified};

impl ProjectChecks<'_> {
    /// The catalog documents of `version`, whose table entries are `tables`.
    pub(super) fn catalog_documents(
        &self,
        version: &VersionRef,
        verified: &Verified,
        tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        let previous = self.previous_state();
        let mut connection = self.gold.session.connection();
        connection.interrupt_on(self.ports.cancel);
        let partitioned = self.partitioned(connection.as_mut(), version, tables, &previous)?;
        let built = &verified.summaries.built;
        // The schema step 3 read, unless the documents have a later snapshot than it: that of the
        // summaries, or their own (MG-REQ-0211.2).
        let same =
            verified.schema.is_none() || verified.schema_document_id.snapshot == version.as_str();
        let (schema_id, schema) = if built.is_empty() && same {
            (verified.schema_document_id.clone(), verified.schema.clone())
        } else {
            let names: Vec<&str> = built.iter().map(|b| b.plan.name.as_str()).collect();
            let schema = self.build_schema(connection.as_mut(), version, &names)?;
            (schema.id, schema.bytes)
        };
        let builds = summary_builds(verified, &previous);
        let withdrawn = &verified.summaries.withdrawn;
        let mut listed: Vec<Table> = tables
            .iter()
            .filter(|table| !withdrawn.contains(&table.name))
            .cloned()
            .collect();
        // As in the `catalog_schema`, the order never depends on what a run computed.
        listed.sort_by(|left, right| left.name.cmp(&right.name));
        let parts = StateParts {
            results: &verified.integrity.results,
            partitioned: &partitioned,
            builds: &builds,
        };
        let (state_id, state) =
            documents::state(self.ports.environment, version, &schema_id, &listed, &parts)
                .map_err(|message| failure("catalog_state", INTERNAL, message))?;
        Ok(Documents {
            schema_document_id: schema_id,
            schema,
            state_document_id: state_id,
            state,
            model_hash: verified.model_hash.clone(),
        })
    }

    /// The `partitions` of each gold relation whose model has `partition_by`
    /// (MG-REQ-0218.3). A table was written by this publication when its `data_token`
    /// differs from the previous manifest's.
    fn partitioned(
        &self,
        connection: &mut dyn mergus_ports::DatabaseConnection,
        version: &VersionRef,
        tables: &[Table],
        previous: &PreviousState,
    ) -> Result<BTreeMap<String, Partitioning>, StepFailure> {
        let mut partitioned = BTreeMap::new();
        for planned in &self.tables.planned {
            let Some((column, grain)) = partition_by(self.read, &planned.model) else {
                continue;
            };
            let Some(table) = tables.iter().find(|table| table.name == planned.name) else {
                continue;
            };
            let Some(token) = table.data_token.as_deref() else {
                continue;
            };
            let table = Partitioned {
                physical: &table.physical,
                column: &column,
                grain,
                token,
                written: self.previous_token(&table.name) != Some(token),
                previous: previous
                    .partitions
                    .get(&table.name)
                    .map_or(&[], Vec::as_slice),
            };
            let partitions = partitioning(connection, &table, version)
                .map_err(|message| self.storage(&planned.name, "be read", &message))?;
            partitioned.insert(planned.name.clone(), partitions);
        }
        Ok(partitioned)
    }
}

/// The build of each summary the state lists (MG-REQ-0237.8): those built and verified by
/// this publication, and those carried over with the `aggregate_build` of the previous state
/// (MG-REQ-0237.4). A withdrawn summary has none.
fn summary_builds<'a>(
    verified: &'a Verified,
    previous: &'a PreviousState,
) -> BTreeMap<String, SummaryBuild<'a>> {
    let summaries = &verified.summaries;
    let mut builds = BTreeMap::new();
    let mut built: BTreeSet<&str> = BTreeSet::new();
    for summary in &summaries.built {
        built.insert(&summary.plan.name);
        let (Some(status), Some(range)) = (summary.status, summary.plan.range.as_ref()) else {
            continue;
        };
        builds.insert(
            summary.plan.name.clone(),
            SummaryBuild::Built {
                definition_hash: &summary.plan.check.definition_hash,
                coverage: (&range.coverage_from, &range.coverage_to),
                base: &summary.plan.base,
                passed: status == crate::CheckStatus::Passed,
            },
        );
    }
    for check in &verified.summary_checks {
        let Ok(summary) = check.summary() else {
            continue;
        };
        if built.contains(summary.name) || summaries.withdrawn.contains(summary.name) {
            continue;
        }
        if let Some(value) = previous.builds.get(summary.name) {
            builds.insert(summary.name.to_owned(), SummaryBuild::Carried(value));
        }
    }
    builds
}
