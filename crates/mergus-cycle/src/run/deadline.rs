//! The wall time of a run reaches the work in flight (MG-REQ-0718): a watcher sets the token
//! the engines see once the run's limit has passed, so a long DuckDB statement, a Polars
//! child or a load stops at the deadline instead of at the next segment or batch.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use mergus_ports::CancelToken;

use super::limits::Meter;

/// How often the watcher looks at the clock and the run's token.
const POLL: Duration = Duration::from_millis(20);

/// Runs `body` with the token the engines watch. Without a wall-time limit, that is the
/// run's own token. With one, it is a token of its own, which a watcher sets when the run's
/// token is set or the limit has passed; the run's token, the caller's, is left untouched.
pub(crate) fn watched<T>(
    run: &CancelToken,
    meter: &Meter<'_>,
    body: impl FnOnce(&CancelToken) -> T,
) -> T {
    if !meter.watches_time() {
        return body(run);
    }
    let engines = CancelToken::new();
    let (done, finished) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let engines = &engines;
        scope.spawn(move || {
            loop {
                if run.is_cancelled() || meter.check_time().is_err() {
                    engines.cancel();
                    break;
                }
                // Waits in real time: a simulated clock moves only when its test moves it.
                match finished.recv_timeout(POLL) {
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        let result = body(engines);
        // The watcher stops at once; it is joined when the scope ends.
        drop(done);
        result
    })
}
