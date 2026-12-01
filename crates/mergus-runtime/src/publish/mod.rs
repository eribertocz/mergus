//! Stage 6, the publication (MG-REQ-0901, MG-REQ-0902, MG-REQ-0502), the level and the
//! guarantee of each gold table (MG-REQ-0911, MG-REQ-0522) and the expiry of gold within the
//! rollback window (MG-REQ-0904), and the tests of the candidates before the commit
//! (MG-REQ-0811, MG-REQ-0803, MG-REQ-0816).

mod error;
mod expire;
mod invariant;
mod level;
mod manifest;
mod quality;
mod stage;

pub use error::{PublicationStep, PublishError};
pub use expire::{ExpireError, expire_gold};
pub use level::{Guarantee, TableMode, gold_capabilities, guarantee, plan_levels, table_level};
pub use quality::{TableTests, test_candidates};
pub use stage::{Documents, GoldTable, PublicationChecks, Published, Stage6, publish};
