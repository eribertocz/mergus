//! Stage 6: judge the candidates and publish gold, catalog and manifest.
//!
//! [`publish`] tests the candidates, builds the summaries and runs the checks of Menura on them,
//! then copies all of it to the store in one transaction, writes the documents and the manifest
//! and moves the pointer, stopping at the first failure, so a run publishes every table or none
//! (MG-REQ-0901, MG-REQ-0906). [`finish_left`] ends a publication that stopped after its commit
//! (MG-REQ-0906.4). It is the
//! only writer of gold (MG-REQ-0502). [`plan_levels`] gives each gold table its level at
//! stage 2 (MG-REQ-0911), which the manifest stores, and [`guarantee`] its guarantee
//! (MG-REQ-0522). [`expire_gold`] keeps every version a manifest inside the rollback window
//! references (MG-REQ-0904). [`run_checks`] runs Menura's integrity checks, except those of
//! kind `summary`, on a session where [`pin_sources`] makes each source name read its pinned
//! version: zero rows pass, only the row count is reported, and a check that errors or runs
//! past [`CHECK_TIME_LIMIT`] is omitted with an `MG-0210` warning (MG-REQ-0234,
//! MG-REQ-0235). Each summary is built from its check of kind `summary`, and its checks run on
//! it, before the transaction (MG-REQ-0237, MG-REQ-0258.2).
//!
//! A run publishes with [`publish_run`] once stage 5 has no failed step (MG-REQ-0719): the gold
//! models of the plan from their candidates, with the tests, the integrity checks of the
//! project's Ossie model and the catalog documents built from the project. Each quality output
//! is a [`QualityRecord`] its [`QualityRecorder`] gets as it ends, before the gate decides: the
//! result of each test and integrity check (MG-REQ-0813), the sample of the failing rows of
//! each test (MG-REQ-0815), the [`ColumnProfile`] of every column of every candidate
//! (MG-REQ-0818) and, when no test blocks, the volume and freshness monitors of every gold
//! table of the plan on its [`MonitorHistory`] (MG-REQ-0817).
//! [`publication_target`] tells, before anything is executed, whether a run publishes and
//! refuses one that cannot (MG-REQ-0719.4 to .6); [`lost_metrics`] refuses the project that lost
//! the semantic model it was published with (MG-REQ-0751.4).
//!
//! Step 1 checks the schema gate with [`schema_gate`], before anything is committed
//! (MG-REQ-0720.2): the candidate `catalog_schema` described from the candidates, against
//! the vendored JSON Schema of the pinned Menura release (MG-REQ-0210.1), then Menura
//! `validate` on it, blocking on its errors and new `W0*` warnings (MG-REQ-0210.2,
//! MG-REQ-0232). Stage 6 writes no catalog document that does not match its vendored schema.
//!
//! [`acquire`] takes the publisher lease of an environment, which the last step checks
//! through its [`PointerLease`] (MG-REQ-0734). [`judge`] judges the freshness of a
//! [`FreshTable`] (MG-REQ-0731), [`breach_findings`] gives the incidents of those in breach
//! (MG-REQ-1125.1), and [`ProjectPii`] labels the columns that carry PII
//! (MG-REQ-1035).
//!
//! [`manifest_chain`] walks the manifest chain of an environment for `mergus audit verify`
//! (MG-REQ-1054.3); [`current_manifest`] reads the manifest its pointer names (MG-REQ-1229) and
//! [`published_columns`] the columns of one of its tables (MG-REQ-1122.1).
//!
//! The candidates are read where the run cycle leaves them: [`CANDIDATES`], [`RESULT`] and
//! [`RUNS`], in the work folder of the project, and [`scratch_dir`].

#![forbid(unsafe_code)]

mod checksum;
mod freshness;
mod lease;
mod manifest_chain;
mod metrics;
mod names;
mod pii_labels;
mod prod_store;
mod publish;
mod result_tests;
mod schema_gate;
mod stage6;
mod work_zone;

pub use checksum::{Checksummed, file_checksum};
pub use freshness::{
    FRESH_WITHOUT_RAW, FreshTable, Judged, Lineage, Readers, add, breach_findings, breaches,
    fresh_tables, fresh_without_raw, in_breach, judge, with_loads,
};
pub use lease::{
    Detached, Ended, Held, LEASE_HELD, LEASE_LOST, LEASES, LeaseError, PointerLease, Taker,
    acquire, forget_leases, is_leased, live_for_reader, say_lease,
};
pub use manifest_chain::{
    BrokenManifest, ManifestChain, ManifestChainError, chain_from, current_manifest, manifest_chain,
};
pub use mergus_menura::{
    Archive as MenuraArchive, Finder, Found, MenuraError, Origin as MenuraOrigin,
};
pub use metrics::{lost_by_prod, lost_metrics, without_metrics};
pub use names::move_names;
pub use pii_labels::{PiiModel, ProjectPii};
pub use prod_store::{
    PROD_UNREADABLE, ProdUnreadable, prod_warehouse, published_columns, published_in,
};
pub use publish::{
    Beyond, BuiltSummary, CHECK_OMITTED, CHECK_TIME_LIMIT, Candidate, CheckEvent, CheckResult,
    CheckSession, CheckStatus, Documents, Ending, ExpireError, GOLD_STORAGE, GoldGuarantee,
    GoldTable, Guarantee, Integrity, Intermediate, IntermediateRows, OmitCause, OmittedCheck,
    PinnedTable, Previous, PublicationChecks, PublicationStep, PublicationStore, PublishError,
    Published, Results, SUMMARY_GRAIN, SUMMARY_MEMBER_MISSING, Stage6, Summaries, SummaryPlan,
    SummaryRows, TableMode, TableTests, UNSTORABLE_TYPE, Verified, expire_gold, finish_left,
    gold_capabilities, gold_guarantees, guarantee, pin_sources, plan_levels, publish, run_checks,
    table_level, test_candidates,
};
pub use result_tests::{ResultRecord, ResultTests, ResultVerdict, TestedResult};
pub use schema_gate::{
    PublishedSchema, SCHEMA_GATE_FORCED, SchemaChange, SchemaForce, SchemaGateError, schema_gate,
};
pub use stage6::{
    CheckEnded, ColumnProfile, JudgedResults, MonitorHistory, NoRecorder, PublishTarget,
    QualityRecord, QualityRecorder, ResultPorts, RunPublication, StageTests, Stores, TargetError,
    TestPlan, placed_today, publication_target, publish_run, published_results, semantic_model,
    store_results, writable,
};
pub use work_zone::{CANDIDATES, RESULT, RUNS, scratch_dir};

use schema_gate::SCHEMA_GATE_BLOCKED;
