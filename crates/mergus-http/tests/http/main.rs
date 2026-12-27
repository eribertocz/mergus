//! The integration tests of `mergus-http`, in one test binary (MG-REQ-0136.9): a server that
//! listens on this computer, and what it answers to the bytes of a request.

mod actions;
mod gate;
mod live;
mod pages;
mod properties;
#[cfg(test)]
mod support;
