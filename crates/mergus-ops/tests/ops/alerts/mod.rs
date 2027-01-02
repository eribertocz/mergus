//! Alerts (MG-REQ-1124, MG-REQ-1125), in one test binary: the events sent by webhook, those
//! not sent, and one incident per root cause.

#[cfg(test)]
use crate::common;
#[cfg(test)]
mod failures;
#[cfg(test)]
mod roots;
#[cfg(test)]
mod sends;
#[cfg(test)]
mod unopened;
