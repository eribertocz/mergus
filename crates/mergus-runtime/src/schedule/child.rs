//! The child run of the scheduler: its output read as it writes it (MG-REQ-0748.4), and the
//! minute of the next tick (MG-REQ-0748.3).

use std::io::{BufRead, BufReader};
use std::sync::mpsc;

use mergus_ports::{Child, Timestamp};

use super::ScheduleError;

/// Nanoseconds per minute.
const MINUTE: i128 = 60_000_000_000;

/// The lines of the standard output of `child`, read on a thread of their own as it writes
/// them.
pub(super) fn stream(child: &mut dyn Child) -> mpsc::Receiver<String> {
    let (sender, lines) = mpsc::channel();
    if let Some(stdout) = child.take_stdout() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else {
                    return;
                };
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
    }
    lines
}

pub(super) fn start_error(error: mergus_ports::PortError) -> ScheduleError {
    ScheduleError::Start(error.to_string())
}

/// Second 0 of the minute after `now`.
pub(super) fn next_minute(now: Timestamp) -> Timestamp {
    let minute = now.unix_nanos().div_euclid(MINUTE).saturating_add(1);
    Timestamp::from_unix_nanos(minute.saturating_mul(MINUTE))
}
