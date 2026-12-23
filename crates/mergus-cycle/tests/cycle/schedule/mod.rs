//! The scheduler: freshness (MG-REQ-0731, MG-REQ-0732), coalescing (MG-REQ-0735), retries
//! and the brake (MG-REQ-0736 to MG-REQ-0738), the
//! schedule process (MG-REQ-0748) and its state (MG-REQ-0749).

mod decisions;
mod driver;
mod freshness;
mod safety;
mod simultaneous;
mod state;
mod tick;
mod world;
