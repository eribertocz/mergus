//! The automatic volume and freshness monitors of every published table, judged on run
//! history; they act as `warn` and never block (MG-REQ-0817).

/// The most values of history a monitor reads (MG-REQ-0817.2, MG-REQ-0817.3).
pub const MONITOR_HISTORY: usize = 10;

/// The fewest values of history a monitor judges on; with fewer it is skipped
/// (MG-REQ-0817.4).
pub const MIN_MONITOR_HISTORY: usize = 3;

/// Which monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Monitor {
    /// The table's row count (MG-REQ-0817.2).
    Volume,
    /// The seconds since the table's previous publication (MG-REQ-0817.3).
    Freshness,
}

impl Monitor {
    /// Both monitors, in the order they run.
    pub const ALL: [Self; 2] = [Self::Volume, Self::Freshness];

    /// The `test` of its `quality_result` event and of its `ops.quality` rows.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Volume => "volume",
            Self::Freshness => "freshness",
        }
    }
}

/// How a monitor ended (MG-REQ-0817.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MonitorStatus {
    /// The value is inside its bounds.
    Passed,
    /// The value is outside its bounds: a warning.
    Warned,
    /// Too little history, or nothing to measure.
    Skipped,
}

impl MonitorStatus {
    /// The `status` of its `quality_result` event.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Warned => "warned",
            Self::Skipped => "skipped",
        }
    }
}

/// The result of one monitor on one table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorResult {
    /// The model of the table.
    pub model: String,
    /// The monitor.
    pub monitor: Monitor,
    /// What it measured: the `measured` of its `ops.quality` row.
    pub measured: Option<i64>,
    /// How it ended.
    pub status: MonitorStatus,
}

impl MonitorResult {
    /// The `failing_rows` of its event and row: 1 when `warned`, else 0 (MG-REQ-0817.1).
    #[must_use]
    pub fn failing_rows(&self) -> i64 {
        i64::from(self.status == MonitorStatus::Warned)
    }
}

/// The volume monitor of `model`, whose row count is `count`, on `history`, the `measured`
/// of its last [`MONITOR_HISTORY`] `volume` rows: `warned` when the count is
/// below half or above twice their median (MG-REQ-0817.2).
#[must_use]
pub fn volume(model: &str, count: Option<i64>, history: &[i64]) -> MonitorResult {
    let status = judge(count, history, |value, twice_median| {
        let value = i128::from(value);
        4 * value < twice_median || value > twice_median
    });
    result(model, Monitor::Volume, count, status)
}

/// The freshness monitor of `model`, which measured `seconds` since its previous publication
/// (`None` without one), on `history`, the non-null `measured` of its last
/// [`MONITOR_HISTORY`] `freshness` rows: `warned` when the value is above twice
/// their median (MG-REQ-0817.3).
#[must_use]
pub fn freshness(model: &str, seconds: Option<i64>, history: &[i64]) -> MonitorResult {
    let status = judge(seconds, history, |value, twice_median| {
        i128::from(value) > twice_median
    });
    result(model, Monitor::Freshness, seconds, status)
}

fn result(
    model: &str,
    monitor: Monitor,
    measured: Option<i64>,
    status: MonitorStatus,
) -> MonitorResult {
    MonitorResult {
        model: model.to_owned(),
        monitor,
        measured,
        status,
    }
}

/// `skipped` without a value or with fewer than [`MIN_MONITOR_HISTORY`] values among the
/// first [`MONITOR_HISTORY`] of `history`; otherwise `warned` when `outside(value, 2 × median)`.
fn judge(
    value: Option<i64>,
    history: &[i64],
    outside: impl Fn(i64, i128) -> bool,
) -> MonitorStatus {
    let history = &history[..history.len().min(MONITOR_HISTORY)];
    match value {
        Some(value) if history.len() >= MIN_MONITOR_HISTORY => {
            if outside(value, twice_median(history)) {
                MonitorStatus::Warned
            } else {
                MonitorStatus::Passed
            }
        }
        _ => MonitorStatus::Skipped,
    }
}

/// Twice the median of `values`, exactly: the sum of the two middle values when their
/// number is even. `values` is not empty.
fn twice_median(values: &[i64]) -> i128 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let middle = sorted.len() / 2;
    let at = |index: usize| sorted.get(index).copied().map_or(0, i128::from);
    if sorted.len() % 2 == 1 {
        2 * at(middle)
    } else {
        at(middle - 1) + at(middle)
    }
}

#[cfg(test)]
mod tests {
    use super::{MonitorStatus, freshness, volume};

    #[test]
    fn the_volume_warns_below_half_or_above_twice_the_median() {
        let status = |count: i64, history: &[i64]| volume("t", Some(count), history).status;
        assert_eq!(status(100, &[100, 100]), MonitorStatus::Skipped);
        assert_eq!(status(50, &[100, 90, 110]), MonitorStatus::Passed);
        assert_eq!(status(49, &[100, 90, 110]), MonitorStatus::Warned);
        assert_eq!(status(200, &[100, 90, 110]), MonitorStatus::Passed);
        assert_eq!(status(201, &[100, 90, 110]), MonitorStatus::Warned);
        // The median of an even number of values is the mean of the two middle ones.
        assert_eq!(status(5, &[10, 20, 1, 100]), MonitorStatus::Warned);
        assert_eq!(status(8, &[10, 20, 1, 100]), MonitorStatus::Passed);
        // Only the first 10 values of the history count.
        let mut history = vec![10; 10];
        history.extend([1000; 5]);
        assert_eq!(status(10, &history), MonitorStatus::Passed);
    }

    #[test]
    fn freshness_warns_above_twice_the_median_and_skips_without_a_publication() {
        let status = |seconds, history: &[i64]| freshness("t", seconds, history).status;
        assert_eq!(
            status(Some(7200), &[3600, 3600, 3600]),
            MonitorStatus::Passed
        );
        assert_eq!(
            status(Some(7201), &[3600, 3600, 3600]),
            MonitorStatus::Warned
        );
        assert_eq!(status(Some(1), &[3600, 3600, 3600]), MonitorStatus::Passed);
        assert_eq!(status(None, &[3600, 3600, 3600]), MonitorStatus::Skipped);
        let warned = freshness("t", Some(9000), &[3600, 3600, 3600]);
        assert_eq!((warned.failing_rows(), warned.measured), (1, Some(9000)));
        assert_eq!(freshness("t", None, &[]).failing_rows(), 0);
    }
}
