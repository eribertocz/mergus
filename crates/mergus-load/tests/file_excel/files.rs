//! The world and the stores of the file tests of `tests/load`, which this binary shares.

// reason: each binary uses a part of what the two modules offer.
#[allow(dead_code)]
#[path = "../load/raw/memory.rs"]
pub mod memory;
// reason: each binary uses a part of what the two modules offer.
#[allow(dead_code)]
#[path = "../load/files/world.rs"]
pub mod world;
