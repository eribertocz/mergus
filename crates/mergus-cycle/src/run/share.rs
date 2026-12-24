//! The part of the machine each model of a run gets (MG-REQ-0716): until the governor of
//! MG-REQ-1501, an equal share of 70 % of the memory and of all the processors, between the
//! models of the plan that can run at once. What runs beside no model gets the whole of it.

use std::collections::BTreeSet;
use std::num::NonZeroU32;

use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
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

/// The database of what runs beside no model, and what the models share.
pub struct Shared {
    /// The database whose sessions each get the whole of the share.
    pub database: Box<dyn Database>,
    /// What the models divide, with [`Run::with_resources`].
    pub resources: Resources,
}

impl Run<'_> {
    /// The run with its models sharing `resources`: no more of them at once than
    /// [`Share::models`], each step told its [`Share::session`].
    #[must_use]
    pub fn with_resources(mut self, resources: Resources) -> Self {
        self.resources = Some(resources);
        self
    }
}

/// How many of `steps`, those of a plan in its order, run at once at most, and the limit of the
/// sessions of each, when they share `resources` and at most `max_parallel` run at once.
pub(super) fn share_of(
    steps: &[Step],
    max_parallel: i64,
    resources: Option<Resources>,
) -> (usize, Option<SessionLimit>) {
    let planned = usize::try_from(max_parallel).unwrap_or(1).max(1);
    let Some(resources) = resources else {
        return (planned, None);
    };
    let most = u32::try_from(planned.min(together(steps))).unwrap_or(u32::MAX);
    let share = Share::of(resources, NonZeroU32::new(most).unwrap_or(NonZeroU32::MIN));
    let models = usize::try_from(share.models.get()).unwrap_or(usize::MAX);
    (models, Some(share.session))
}

/// A number the computed steps of `steps` that can run together never pass: into how many
/// chains, each step reading the one before, one walk divides them. No two steps of a chain run
/// together. It is 1 for one model and for a chain of models.
fn together(steps: &[Step]) -> usize {
    let mut chains: usize = 0;
    let mut ends: BTreeSet<&str> = BTreeSet::new();
    for step in steps {
        if step.action != StepAction::Compute {
            continue;
        }
        if !step.inputs.iter().any(|input| ends.remove(input.as_str())) {
            chains = chains.saturating_add(1);
        }
        ends.insert(&step.model);
    }
    chains
}

/// `database` with each session limited to the whole of the share, for what runs beside no
/// model, and the resources its models share; `None` for a database without resources.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the resources of the machine cannot be found.
pub fn sharing(database: &dyn Database) -> Result<Option<Shared>, PortError> {
    let Some(resources) = database.resources()? else {
        return Ok(None);
    };
    let whole = Share::of(resources, NonZeroU32::MIN).session;
    let limited = database.limited_to(whole);
    Ok(limited.map(|database| Shared {
        database,
        resources,
    }))
}

/// The database of `shared`, for what runs beside no model, and `cycle` with its models sharing
/// the machine (MG-REQ-0716); both as they are without one.
pub fn with_share<'s>(
    shared: Option<&'s Shared>,
    database: &'s dyn Database,
    cycle: Run<'s>,
) -> (&'s dyn Database, Run<'s>) {
    match shared {
        Some(shared) => (
            shared.database.as_ref(),
            cycle.with_resources(shared.resources),
        ),
        None => (database, cycle),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction, StepReason, StepRefresh};
    use mergus_ports::real::RealDatabase;
    use mergus_ports::{Database as _, Resources};
    use mergus_sim::{DatabaseFaults, SimDatabase};

    use super::{Share, share_of, sharing, together};

    /// The step of `model`, which reads `inputs`.
    fn step(model: &str, inputs: &[&str]) -> Step {
        Step {
            model: model.to_owned(),
            model_id: model.to_owned(),
            fingerprint: String::new(),
            inputs: inputs.iter().map(|&input| input.to_owned()).collect(),
            action: StepAction::Compute,
            reason: StepReason::NoResult,
            refresh: StepRefresh::Full,
            parallel_group: 1,
            incremental: None,
            segments: None,
            boundaries: None,
            periods: None,
        }
    }

    #[test]
    fn mg_req_0716_only_models_that_can_run_together_share() {
        let chain = [step("a", &["raw.a"]), step("b", &["a"]), step("c", &["b"])];
        assert_eq!(together(&chain), 1);
        assert_eq!(together(&chain[..1]), 1);
        assert_eq!(together(&[]), 0);
        let mut two = chain.to_vec();
        two.extend([step("d", &[]), step("e", &["d"])]);
        assert_eq!(together(&two), 2);
        let fan = [
            step("a", &[]),
            step("b", &["a"]),
            step("c", &["a"]),
            step("d", &["b", "c"]),
        ];
        assert_eq!(together(&fan), 2);
        // A skipped step runs nothing, and what reads it waits for nothing.
        let mut skipped = chain.to_vec();
        skipped[1].action = StepAction::Skip;
        assert_eq!(together(&skipped), 2);

        let resources = Resources {
            memory: 1000,
            processors: NonZeroU32::new(8).unwrap(),
        };
        let threads = |steps: &[Step], max_parallel| {
            let (models, limit) = share_of(steps, max_parallel, Some(resources));
            (models, limit.unwrap().threads.get())
        };
        assert_eq!(threads(&chain, 4), (1, 8));
        assert_eq!(threads(&[], 4), (1, 8));
        assert_eq!(threads(&two, 4), (2, 4));
        assert_eq!(threads(&two, 1), (1, 8));
        assert_eq!(share_of(&two, 4, None), (4, None));
        assert_eq!(share_of(&two, 0, None), (1, None));
    }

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

    #[test]
    fn mg_req_0716_what_runs_beside_no_model_gets_the_whole_share() {
        let database = RealDatabase::new(std::path::Path::new("cache"));
        let resources = database.resources().unwrap().unwrap();
        let shared = sharing(&database).unwrap().unwrap();
        assert_eq!(shared.resources, resources);
        let whole = Share::of(resources, NonZeroU32::MIN).session;
        assert_eq!(shared.database.session_limit(), Some(whole));
        assert!(
            sharing(&SimDatabase::new(1, DatabaseFaults::default()))
                .unwrap()
                .is_none()
        );
    }
}
