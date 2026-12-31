//! What a command that writes in the store holds: the run lock, the publisher lease and the store
//! where the project says it is, taken in that order before anything is loaded or changed.

use std::path::Path;

use mergus_cycle::{
    ProjectView, Run, RunError, SharedLock, Stop, WorkContext, check_stores, sharing, with_share,
};
use mergus_ports::{Database, Python};
use mergus_project::{ReadProject, Warehouse};
use mergus_publish::{Detached, Held};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::moving::moved_meanwhile;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::{lease, limits};

/// The lease of a command that ended, for the finalizer.
type Left = (Detached, Option<SharedLock>);

/// What a command that writes in the store holds.
pub(crate) struct Hold<'s> {
    cycle: Run<'s>,
    database: &'s dyn Database,
    /// The work folder of the project.
    work: &'s Path,
    held: Option<Held<'s>>,
    /// The lock of the run that another computer sees (MG-REQ-0540.4).
    shared: Option<SharedLock>,
}

impl<'s> Hold<'s> {
    /// Takes the run lock of the project of `view`, then the lease beside the pointer of
    /// `warehouse`, when the command may move it.
    ///
    /// # Errors
    ///
    /// Halts with why it cannot: another command writes, the catalog moved meanwhile, or the store
    /// is not where the project says.
    pub(crate) fn take(
        ports: &'s Ports<'_>,
        invocation: &Invocation,
        (view, database, work): (&'s ProjectView, &'s dyn Database, &'s Path),
        warehouse: Option<&Warehouse>,
        output: &mut Output<'_>,
    ) -> Result<Self, Halt> {
        let read = &view.read;
        let run_id = output.run_id().to_owned();
        let mut cycle = begin(ports, invocation, (read, work), &run_id).map_err(Stop::from)?;
        // MG-REQ-1102.6: the finalizer removes the scratch directory and the run lock after the
        // journal load, the report and the lease; the run keeps its lock until then.
        output.keep_zone(cycle.hand_over());
        if let Some(moved) = moved_meanwhile(ports, &read.root, &read.configuration)? {
            return Err(moved.into());
        }
        // MG-REQ-0734.1: the lease is taken after the run lock and before anything is extracted
        // or changed.
        let taken = match warehouse {
            Some(warehouse) => {
                let taken = lease::take(ports, invocation, &read.root, warehouse, &run_id)?;
                Some(taken.map_err(|diagnostic| *diagnostic)?)
            }
            None => None,
        };
        // MG-REQ-0530.3: a store that moved is whole, or the run stops before it writes anything.
        // It is opened under the run lock and the lease, so never while another run commits to it.
        let misplaced = check_stores(&ports.cycle(), database, view);
        if !misplaced.is_empty() {
            return Err(misplaced.into());
        }
        let (held, shared) = taken.unzip();
        if let Some(held) = &held {
            let of_project = (read.root.as_path(), &read.configuration);
            lease::end_left(ports, of_project, ports.env, held, output)?
                .map_err(|diagnostic| *diagnostic)?;
        }
        Ok(Self {
            cycle,
            database,
            work,
            held,
            shared: shared.flatten(),
        })
    }

    /// What `body` returns of the run cycle and what its works need, with DuckDB spilling into the
    /// private scratch directory of the run, which is removed with it (MG-REQ-1053.2), and the
    /// lease, which the finalizer removes after the journal load and the report (MG-REQ-1102.6):
    /// `None` when `body` failed, since then it expires.
    pub(crate) fn working<R>(
        self,
        ports: &'s Ports<'_>,
        python: Option<&dyn Python>,
        body: impl FnOnce(&WorkContext<'_>, &Run<'_>, Option<&Held<'_>>) -> Result<R, Halt>,
    ) -> (Result<R, Halt>, Option<Left>) {
        let spilling = self.database.spilling_to(self.cycle.scratch());
        let database = spilling.as_deref().unwrap_or(self.database);
        let shared = match sharing(database) {
            Ok(shared) => shared,
            Err(error) => return (Err(CommandError::Port(error).into()), None),
        };
        let (database, cycle) = with_share(shared.as_ref(), database, self.cycle);
        let context = WorkContext {
            ports: ports.cycle(),
            database,
            python,
            scratch: cycle.scratch().to_path_buf(),
            work: self.work.to_path_buf(),
        };
        let worked = body(&context, &cycle, self.held.as_ref());
        let left = match &worked {
            Err(Halt::Failed(_)) => None,
            _ => self.held.map(|held| (held.detach(), self.shared)),
        };
        (worked, left)
    }
}

/// Begins the run `run_id` of `read` in the work folder `work` with its limits (MG-REQ-0718) and
/// the `wall_time` of its models (MG-REQ-0739.2).
fn begin<'a>(
    ports: &'a Ports<'_>,
    invocation: &Invocation,
    (read, work): (&'a ReadProject, &'a Path),
    run_id: &str,
) -> Result<Run<'a>, RunError> {
    Run::begin_with_limits(
        ports.files,
        work,
        run_id,
        ports.cancel.clone(),
        limits::of(invocation, limits::of_project(&read.configuration)),
        ports.clock,
    )
    .map(|run| {
        let models = read.models.iter().map(|model| model.options.name.clone());
        run.with_models(models.collect())
            .with_model_wall_times(mergus_cycle::model_wall_times(read))
    })
}
