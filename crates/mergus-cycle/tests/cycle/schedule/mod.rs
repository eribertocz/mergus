//! The scheduler: coalescing (MG-REQ-0735), retries
//! and the brake (MG-REQ-0736 to MG-REQ-0738), the
//! schedule process (MG-REQ-0748) and its state (MG-REQ-0749).

mod decisions;
mod driver;
mod safety;
#[path = "../../../../mergus-load/tests/load/simulation.rs"]
mod simulation;
mod simultaneous;
mod state;
mod tick;
mod world;
