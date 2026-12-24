//! The cancel token of a run (MG-REQ-0708.1).

/// Whether a run is cancelled: the type of `mergus-ports`, so the run cycle passes the same
/// token down to the engines, which stop a running Polars child or DuckDB segment with it.
pub use mergus_ports::CancelToken;

/// The exit code of a cancelled run (MG-REQ-0708.2).
pub const CANCELLED_EXIT_CODE: u8 = 7;
