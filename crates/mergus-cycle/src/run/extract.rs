//! The extractions of a run, before any segment (MG-REQ-0704).

use mergus_load::Extraction;
use mergus_ports::CancelToken;

use super::execute::halted;
use super::limits::Meter;
use super::{Executed, RunError};

/// The codes of an extraction failure that stops its table only: a decided column the source
/// lacks (`MG-1005`, MG-REQ-1031.1) and a breaking change (`MG-0405`, MG-REQ-0407).
const TABLE_ONLY: [&str; 2] = ["MG-1005", "MG-0405"];

/// Runs `extractions` in order; `Some` when the run's token cancelled them. `cancel` is that
/// token, and `engines` the one the extractions see. A failure that stops one table only lets
/// the other extractions run, then fails the run (MG-REQ-1031.1, MG-REQ-0407).
pub(crate) fn extract(
    extractions: &mut [Extraction<'_>],
    (cancel, engines): (&CancelToken, &CancelToken),
    meter: &Meter<'_>,
) -> Result<Option<Executed>, RunError> {
    let mut stopped = None;
    for extraction in extractions {
        if cancel.is_cancelled() {
            return Ok(Some(Executed::Cancelled));
        }
        if let Err(failure) = extraction(engines) {
            // An extraction stopped by the token ends the run cancelled (MG-REQ-0708),
            // or stopped at its wall time (MG-REQ-0718).
            if halted((cancel, engines), meter)? {
                return Ok(Some(Executed::Cancelled));
            }
            if failure.code.is_some_and(|code| TABLE_ONLY.contains(&code)) {
                stopped.get_or_insert(failure);
                continue;
            }
            return Err(RunError::Extraction(failure));
        }
    }
    match stopped {
        Some(failure) => Err(RunError::Extraction(failure)),
        None => Ok(None),
    }
}
