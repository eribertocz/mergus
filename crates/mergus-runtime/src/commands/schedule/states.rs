//! The states of the schedules of a project, in its operations (MG-REQ-0536.2).

use mergus_contracts::{Text, Told};
use mergus_ops::{Changed, OpsSettings, read_schedule, update_schedule};
use mergus_schedule::StateStore;

use crate::commands::ports::Ports;

/// The states in the operations of `settings`.
pub(crate) struct OpsSchedule<'s, 'a> {
    pub(crate) ports: &'s Ports<'a>,
    pub(crate) settings: &'s OpsSettings,
}

impl StateStore for OpsSchedule<'_, '_> {
    fn read(&self, environment: &str) -> Result<Option<String>, Text> {
        let database = self.ports.operations().map_err(|error| error.text())?;
        read_schedule(database, self.ports.files, self.settings, environment)
            .map_err(|error| error.text())
    }

    fn update(
        &self,
        environment: &str,
        change: &mut dyn FnMut(Option<&str>) -> Changed,
    ) -> Result<(), Text> {
        let database = self.ports.operations().map_err(|error| error.text())?;
        let ports = (database, self.ports.files, self.ports.clock);
        update_schedule(ports, self.settings, environment, change).map_err(|error| error.text())
    }
}
