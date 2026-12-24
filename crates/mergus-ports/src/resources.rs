//! The memory and the processors DuckDB can use, and the part of them one session gets
//! (MG-REQ-0716).

use std::num::NonZeroU32;

/// The memory and the processors of the machine, or of the container the process runs in when
/// it has less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resources {
    /// The memory, in bytes.
    pub memory: u64,
    /// The processors.
    pub processors: NonZeroU32,
}

/// What one DuckDB session may use at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionLimit {
    /// The memory, in bytes: DuckDB spills what needs more.
    pub memory: u64,
    /// The threads that run its statements.
    pub threads: NonZeroU32,
}
