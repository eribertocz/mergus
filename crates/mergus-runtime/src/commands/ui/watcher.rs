//! What happens in a project, whoever does it: a page, a terminal, the scheduler or an editor
//! (MG-REQ-1432.1).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ops::{Follower, OpsSettings, incident_states};
use mergus_ports::{Database, FileSystem};
use serde_json::{Value, json};

use crate::commands::dev::watch::Watched;
use crate::commands::error::CommandError;
use crate::commands::ops;
use crate::commands::ports::Ports;
use crate::{Listening, LiveEvent};

/// Every how many looks the files of the project are looked at: they are many, and are saved by
/// hand.
const FILES_EVERY: u32 = 5;

/// The file whose settings say where operations is.
const PROJECT_TOML: &str = "code/project.toml";

/// Watches a project and tells the pages what changes in it. It takes no lock of the project.
pub(super) struct Watcher<'a> {
    ports: crate::Ports<'a>,
    root: &'a Path,
    listening: &'a dyn Listening,
    settings: OpsSettings,
    journals: Follower<'a>,
    project: Watched<'a>,
    incidents: Incidents<'a>,
    looks: u32,
}

impl<'a> Watcher<'a> {
    /// Watches the project at `root` from now on, for the pages of `listening`.
    pub(super) fn new(
        ports: &Ports<'a>,
        root: &'a Path,
        listening: &'a dyn Listening,
    ) -> Result<Self, CommandError> {
        let settings = ops::settings(ports, root)?;
        Ok(Self {
            root,
            listening,
            journals: Follower::new(ports.files, ports.ops_database, settings.clone()),
            project: Watched::new(ports.files, root),
            incidents: Incidents::new(ports.files, ports.ops_database, &settings),
            settings,
            looks: 0,
            ports: ports.machine(),
        })
    }

    /// Tells what happened since the last look.
    pub(super) fn look(&mut self) {
        let followed = self.journals.look();
        if followed.missed {
            self.tell("resync", &json!({}));
        }
        for event in &followed.events {
            self.tell("mergus_events", event);
            // The pointer of an environment moved.
            if event["type"] == "published" {
                let moved = json!({
                    "environment": event["environment"],
                    "manifest_id": event["manifest_id"],
                });
                self.tell("published", &moved);
            }
        }
        for (incident_id, state) in self.incidents.moved() {
            let moved = json!({ "incident_id": incident_id, "state": state });
            self.tell("incident", &moved);
        }
        self.looks = self.looks.wrapping_add(1);
        if self.looks.is_multiple_of(FILES_EVERY) {
            self.files();
        }
    }

    /// Tells the files of the project that changed.
    fn files(&mut self) {
        let Some(saved) = self.project.saved() else {
            return;
        };
        let paths: Vec<String> = saved.files.into_iter().chain(saved.deleted).collect();
        if paths.iter().any(|path| path == PROJECT_TOML) {
            self.moved_ops();
        }
        self.tell("project_changed", &json!({ "paths": paths }));
    }

    /// Follows the operations that `project.toml` names now, when they are others.
    fn moved_ops(&mut self) {
        let Ok(settings) = ops::settings(&self.ports, self.root) else {
            return;
        };
        if settings.place.name() != self.settings.place.name()
            || settings.work != self.settings.work
        {
            self.journals =
                Follower::new(self.ports.files, self.ports.ops_database, settings.clone());
            self.incidents = Incidents::new(self.ports.files, self.ports.ops_database, &settings);
            self.settings = settings;
            self.tell("resync", &json!({}));
        }
    }

    fn tell(&self, name: &'static str, data: &Value) {
        self.listening.tell(LiveEvent {
            name,
            data: data.to_string(),
        });
    }
}

/// The incidents of operations, read again after they change.
struct Incidents<'a> {
    operations: mergus_ops::Watched<'a>,
    /// The state of each incident when they were last read; `None` until they are read once.
    states: Option<BTreeMap<String, String>>,
}

impl<'a> Incidents<'a> {
    /// The incidents of `settings`, whose states now are told to nobody.
    fn new(
        files: &'a dyn FileSystem,
        database: Option<&'a dyn Database>,
        settings: &OpsSettings,
    ) -> Self {
        let mut incidents = Self {
            operations: mergus_ops::Watched::new(files, database, settings),
            states: None,
        };
        incidents.moved();
        incidents
    }

    /// The incidents opened, or moved to another state, since the last look, each with its
    /// state. Operations that cannot be read now are read at the next look.
    fn moved(&mut self) -> BTreeMap<String, String> {
        let Some(states) = self.operations.changed(incident_states) else {
            return BTreeMap::new();
        };
        let Some(before) = self.states.replace(states.clone()) else {
            return BTreeMap::new();
        };
        states
            .into_iter()
            .filter(|(id, state)| before.get(id) != Some(state))
            .collect()
    }
}
