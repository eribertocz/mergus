//! The run cycle: stages 1 to 4 (MG-REQ-0701 to MG-REQ-0703), stage 5 and its candidates
//! (MG-REQ-0704, MG-REQ-0705), the work zone across runs (MG-REQ-0503, MG-REQ-0707,
//! MG-REQ-0708), two runs at once (MG-REQ-0503.3), the finalizer (MG-REQ-0709) and the run
//! limits (MG-REQ-0718), on the simulated file system and the real DuckDB in memory.

mod cancel;
mod events;
mod execute;
mod extractions;
pub mod finalizer;
pub(crate) mod fixture;
mod leased;
mod limits;
mod live;
mod model_time;
#[path = "../../../../mergus-load/tests/load/raw/on_disk.rs"]
mod on_disk;
mod owned;
mod race;
pub(crate) mod raw_inputs;
mod results;
mod resume;
mod same_result;
mod scanned;
mod small_project;
mod stages;
mod tested;
mod unproved;
