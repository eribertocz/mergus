//! Stage 6, the publication (MG-REQ-0901, MG-REQ-0906, MG-REQ-0502), the level and the
//! guarantee of each gold table (MG-REQ-0911, MG-REQ-0522) and the expiry of gold within the
//! rollback window (MG-REQ-0904), and the tests of the candidates before the commit
//! (MG-REQ-0811, MG-REQ-0803, MG-REQ-0816), Menura's integrity checks on the candidates and,
//! for the tables kept, on their pinned versions (MG-REQ-0234, MG-REQ-0235), which block the
//! publication under `strict_integrity` (MG-REQ-0805), and the quality each table carries,
//! with the warnings it inherits through lineage (MG-REQ-0819), and the summaries built from
//! the checks of kind `summary` (MG-REQ-0237).

mod conform;
mod error;
mod evidence;
mod expire;
mod integrity;
mod invariant;
mod level;
mod lineage;
mod manifest;
mod quality;
mod record;
mod results;
mod sources;
mod stage;
mod step1;
mod steps;
mod storable;
mod store;
mod summary;
mod write;
mod written;

pub use error::{GOLD_STORAGE, PublicationStep, PublishError, UNSTORABLE_TYPE};
pub use expire::{ExpireError, expire_gold};
pub use integrity::{
    CHECK_OMITTED, CHECK_TIME_LIMIT, CheckEvent, CheckResult, CheckSession, CheckStatus, Integrity,
    OmitCause, OmittedCheck, run_checks,
};
pub(crate) use integrity::{Ended, count_rows, timed};
pub use level::{
    GoldGuarantee, Guarantee, TableMode, gold_capabilities, gold_guarantees, guarantee,
    plan_levels, table_level,
};
pub use manifest::Previous;
pub use quality::{TableTests, test_candidates};
pub use record::{Ending, finish_left};
pub use results::{Beyond, Candidate, GoldTable, Intermediate, Results, Rows as IntermediateRows};
pub(crate) use sources::unpin_sources;
pub use sources::{PinnedTable, pin_sources};
pub use stage::{Documents, PublicationChecks, Published, Stage6, Verified, publish};
pub(crate) use step1::blocked;
pub use store::PublicationStore;
pub use summary::{
    BuiltSummary, SUMMARY_GRAIN, SUMMARY_MEMBER_MISSING, Summaries, SummaryPlan, SummaryRows,
};
