//! The part of the machine each model of a run gets (MG-REQ-0716): until the governor of
//! MG-REQ-1501, an equal share of 70 % of the memory and of
//! all the processors.

use std::num::NonZeroU32;

use mergus_ports::{Database, PortError, Resources, SessionLimit};

use super::Run;

/// How the models of a run share the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    /// How many models run at once at most: `max_parallel`, or fewer when there are
    /// not as many processors, as each needs one.
    pub models: NonZeroU32,
    /// What the DuckDB session of each may use.
    pub session: SessionLimit,
}

impl Share {
    /// The share of `resources` of each model when at most `max_parallel` run at once. One
    /// model always runs, with one thread at least.
    #[must_use]
    pub fn of(resources: Resources, max_parallel: NonZeroU32) -> Self {
        let processors = resources.processors;
        let models = max_parallel.min(processors);
        let threads = NonZeroU32::new(processors.get() / models);
        let memory = resources.memory / 10 * 7;
        Self {
            models,
            session: SessionLimit {
                memory: memory / u64::from(models.get()),
                threads: threads.unwrap_or(NonZeroU32::MIN),
            },
        }
    }
}

/// A database whose sessions are limited to their share, and the share.
pub struct Shared {
    /// The database of the models of the run.
    pub database: Box<dyn Database>,
    /// The share of each.
    pub share: Share,
}

impl Run<'_> {
    /// The run with at most `models` models at once, whatever its plan allows
    /// ([`Share::models`]).
    #[must_use]
    pub fn with_models_at_once(mut self, models: NonZeroU32) -> Self {
        self.models_at_once = Some(models);
        self
    }
}

/// How many models of a plan with `max_parallel` run at once when the machine lets `most`.
pub(super) fn models_at_once(max_parallel: i64, most: Option<NonZeroU32>) -> usize {
    let planned = usize::try_from(max_parallel).unwrap_or(1).max(1);
    let most = most.and_then(|most| usize::try_from(most.get()).ok());
    planned.min(most.unwrap_or(usize::MAX))
}

/// `database` with each session limited to its share when at most `max_parallel` models run
/// at once; `None` for a database without resources to share.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the resources of the machine cannot be found.
pub fn sharing(
    database: &dyn Database,
    max_parallel: NonZeroU32,
) -> Result<Option<Shared>, PortError> {
    let Some(resources) = database.resources()? else {
        return Ok(None);
    };
    let share = Share::of(resources, max_parallel);
    let limited = database.limited_to(share.session);
    Ok(limited.map(|database| Shared { database, share }))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use mergus_ports::Resources;

    use super::Share;

    #[test]
    fn mg_req_0716_parallelism_respects_budget_of_any_machine() {
        let number = |number: u32| NonZeroU32::new(number).unwrap();
        for processors in 1..=70 {
            for memory in [1_u64 << 28, 4 << 30, 100 << 30] {
                let resources = Resources {
                    memory,
                    processors: number(processors),
                };
                for max_parallel in 1..=20 {
                    let share = Share::of(resources, number(max_parallel));
                    let models = share.models.get();
                    assert!(models <= max_parallel);
                    let used = share.session.memory * u64::from(models);
                    assert!(used <= memory / 10 * 7);
                    // Nothing of the share is left out but what does not divide.
                    assert!(used + u64::from(models) > memory / 10 * 7);
                    let threads = share.session.threads.get() * models;
                    assert!(threads <= processors && threads + models > processors);
                }
            }
        }
    }
}
