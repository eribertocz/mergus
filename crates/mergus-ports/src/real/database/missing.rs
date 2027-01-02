//! The extensions that could not be downloaded a moment ago. DuckDB tries each download several
//! times and waits between them, so a computer without network would wait again for each connection.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::Extension;

/// How long a download that failed is not tried again.
const WAIT: Duration = Duration::from_secs(60);

/// The extensions that could not be downloaded, for every connection of a database.
#[derive(Clone, Debug, Default)]
pub(super) struct Missing(Arc<Mutex<Vec<(Extension, Instant)>>>);

impl Missing {
    /// Runs `download`, unless one of `extension` failed in the last minute; whether it is there.
    pub(super) fn get(&self, extension: Extension, download: impl FnOnce() -> bool) -> bool {
        let mut failed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        failed.retain(|(_, at)| at.elapsed() < WAIT);
        if failed.iter().any(|(name, _)| *name == extension) {
            return false;
        }
        let done = download();
        if !done {
            failed.push((extension, Instant::now()));
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::Missing;
    use crate::Extension;

    #[test]
    fn mg_req_0194_a_download_that_failed_is_not_tried_for_each_connection() {
        let missing = Missing::default();
        let mut tried = 0;
        for _ in 0..3 {
            let another = missing.clone();
            assert!(!another.get(Extension::Sqlite, || {
                tried += 1;
                false
            }));
        }
        assert_eq!(tried, 1);
        // Another extension is not that one, and one that arrives is not remembered.
        assert!(missing.get(Extension::Httpfs, || true));
        assert!(!missing.get(Extension::Httpfs, || false));
    }
}
