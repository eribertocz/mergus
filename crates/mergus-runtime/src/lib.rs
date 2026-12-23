//! The command API: one typed function for every command.
//!
//! Every edge calls these functions, and nothing else, to do what a user asks (MG-REQ-0116).
//!
//! An edge reads what its caller asks into the request of a command, calls the function of that
//! command, and shows what its [`Listener`] hears. The same request gives the same events, the
//! same [`Outcome`] and the same exit code to every edge. Whether to ask for a confirmation,
//! what an idempotency key means, what is journaled and audited, and every exit code are
//! decided here.
//!
//! - [`Ports`] is the machine: its files, clock, network and databases.
//! - [`Call`] is who asks: how to cancel the command, and the [`Person`] who can answer.
//! - A [`Request`] is the options of one command, checked against the one table of commands.
//! - [`Listener`] hears each [`Message`] in order; `run_started` is the first event and carries
//!   the `run_id`, so an edge that does not wait can answer with it.
//! - [`Done`] and [`Stopped`] are how it ended.
//!
//! [`perform`] takes the words of a command line, for an edge whose caller names the command.

#![forbid(unsafe_code)]

mod call;
#[doc(hidden)]
#[allow(
    missing_docs,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    reason = "MG-REQ-0116: `mergus-cli` still reaches what is not behind the command API yet; \
              the last command that moves makes this module private (#810)"
)]
pub mod commands;
mod ended;
mod entries;
mod listener;
mod machine;
mod outcome;
mod request;

pub use call::{Answer, Asked, Call, Person, Ports};
pub use ended::{Done, Stopped};
pub use entries::*;
pub use listener::{Listener, Message, Transcript};
pub use machine::on_this_machine;
pub use outcome::Outcome;
pub use request::Request;

pub use commands::diagnostic::Resolved;
pub use commands::error::CliError as CommandError;
pub use commands::table::Command;
pub use mergus_contracts::{Diagnostic, Location};
pub use mergus_ports::CancelToken;
