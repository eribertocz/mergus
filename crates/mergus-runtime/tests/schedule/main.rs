//! The scheduler: freshness (MG-REQ-0731, MG-REQ-0732), coalescing (MG-REQ-0735), the
//! schedule process (MG-REQ-0748) and its state (MG-REQ-0749).

mod driver;
mod freshness;
mod state;
mod tick;
mod world;
