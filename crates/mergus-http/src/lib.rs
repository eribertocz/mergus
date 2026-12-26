//! The Mergus HTTP API and UI files; maps requests onto the command API (phase 0.10).
//!
//! It holds the files of `ui/dist/` inside the program (MG-REQ-1436), so that `mergus ui` needs
//! no internet and no other program. Built without them, it holds one page that says how to
//! build them.
//!
//! [`Server`] is the [`Interface`](mergus_runtime::Interface) of the command `ui`: it serves
//! those files and the API to the browser of the person who started it, and to nothing else
//! (MG-REQ-1431). It knows nothing of a project: the command tells it what happens there, and
//! does what a page asks.

#![forbid(unsafe_code)]

mod api;
mod body;
mod embedded;
mod events;
mod gate;
mod headers;
mod pages;
mod server;
mod sessions;

pub use body::{read_run, read_session};
pub use embedded::{File, IS_BUILT, file, files};
pub use server::Server;
