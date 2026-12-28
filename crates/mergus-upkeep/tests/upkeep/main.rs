//! The integration tests of `mergus-upkeep`, in one test binary so that each system links one
//! program for the crate (MG-REQ-0136.9).

#[cfg(test)]
mod copies;
#[cfg(test)]
mod references;
#[cfg(test)]
mod rollback;
#[cfg(test)]
mod state;
#[cfg(test)]
mod support;
