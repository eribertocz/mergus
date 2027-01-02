//! The integration tests of `mergus-upkeep`, in one test binary so that each system links one
//! program for the crate (MG-REQ-0136.9).

#[cfg(test)]
mod copies;
#[cfg(test)]
mod ending;
#[cfg(test)]
mod moving;
#[cfg(test)]
mod moving_there;
#[cfg(test)]
mod moving_told;
#[cfg(test)]
mod references;
#[cfg(test)]
mod renaming;
#[cfg(test)]
mod renaming_told;
#[cfg(test)]
mod rollback;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/server/mod.rs"]
mod server;
#[cfg(test)]
mod state;
#[cfg(test)]
mod support;
