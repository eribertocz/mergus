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
//! - A [`Request`] is the [`Argument`]s of one command, checked against the one table of
//!   commands; a value never becomes an option.
//! - [`Listener`] hears each [`Message`] in order; `run_started` is the first event and carries
//!   the `run_id`, so an edge that does not wait can answer with it.
//! - [`Interface`] is the server of `mergus ui`, which the edge gives as it gives the ports: the
//!   command starts it, tells it what happens in the project and does what a page asks.
//! - [`Done`] and [`Stopped`] are how it ended.
//!
//! [`perform`] takes the words of a command line, for an edge whose caller names the command.

#![forbid(unsafe_code)]

// The examples and the unit tests share one project, which names the crate as its users do.
#[cfg(test)]
extern crate self as mergus_runtime;

mod call;
mod commands;
mod ended;
mod entries;
mod interface;
mod listener;
mod machine;
mod outcome;
mod request;

pub use call::{Answer, Asked, Call, Person, Ports};
pub use ended::{Done, Stopped};
pub use entries::*;
pub use interface::{
    Action, ActionRequest, Asking, Interface, ListenError, Listening, LiveEvent, Offer, Problem,
    Served,
};
pub use listener::{Listener, Message, Transcript};
pub use machine::on_this_machine;
pub use outcome::{Outcome, Setting};
pub use request::Request;

pub use commands::diagnostic::Resolved;
pub use commands::error::CommandError;
pub use commands::language::language;
pub use mergus_command::catalog::file_in as catalog_file;
pub use mergus_command::{Argument, Command, Help, Presentation, UsageError, Verbosity, help};
pub use mergus_contracts::{Diagnostic, Language, Location, Text};
pub use mergus_ports::CancelToken;
