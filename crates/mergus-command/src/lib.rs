//! The table of every command: its options, its help and how a request is read.
//!
//! Every edge asks with words or with [`Argument`]s, and both are read against [`table`], where
//! each command and its options are defined once (MG-REQ-0263). `mergus-runtime` runs what is
//! read here. [`answers::Answers`] keeps what a request given a key answered (MG-REQ-1313).
//!
//! ```
//! use mergus_command::{Command, args};
//!
//! let words = ["run", "status", "--env", "dev", "0190"].map(str::to_owned);
//! let read = args::parse(&words).unwrap();
//! assert_eq!(read.command, Command::RunStatus);
//! assert_eq!(read.value("--env"), Some("dev"));
//! ```

#![forbid(unsafe_code)]

pub mod answers;
pub mod args;
pub mod catalog;
mod error;
pub mod request;
mod schema;
pub mod settings;
pub mod table;
pub mod values;

pub use args::{Help, Presentation, Verbosity, help};
pub use error::UsageError;
pub use request::Argument;
pub use schema::schema;
pub use table::Command;
