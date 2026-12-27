//! What happens in a project, whoever does it: a page, a terminal, the scheduler or an editor
//! (MG-REQ-1432.1).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ops::{Follower, OpsSettings, incident_states};
use mergus_ports::{Database, Entry, FileSystem};
use serde_json::{Value, json};

use crate::commands::dev::watch::Watched;
use crate::commands::ops;
use crate::commands::ports::Ports;
use crate::{Listening, LiveEvent};

/// Every how many looks the files of the project are looked at: they are many, and are saved by
/// hand.
const FILES_EVERY: u32 = 5;

/// The file whose settings say where the ops directory is.
const PROJECT_TOML: &str = "project.toml";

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
    pub(super) fn new(ports: &Ports<'a>, root: &'a Path, listening: &'a dyn Listening) -> Self {
        let settings = ops::settings(ports, root);
        Self {
            root,
            listening,
            journals: Follower::new(ports.files, settings.clone()),
            project: Watched::new(ports.files, root),
            incidents: Incidents::new(ports.files, ports.ops_database, &settings),
            settings,
            looks: 0,
            ports: ports.machine(),
        }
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

    /// Follows the ops directory that `project.toml` names now, when it is another one.
    fn moved_ops(&mut self) {
        let settings = ops::settings_of(self.ports.files, self.root);
        if settings.database() != self.settings.database() {
            self.journals = Follower::new(self.ports.files, settings.clone());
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

/// The incidents of an ops database, read again after it changes: the server never keeps it
/// open, so a run that ends meanwhile waits for a moment only (MG-REQ-1430.3).
struct Incidents<'a> {
    files: &'a dyn FileSystem,
    database: Option<&'a dyn Database>,
    settings: OpsSettings,
    /// The database and its write-ahead log as they were when it was last read.
    read_at: [Option<Entry>; 2],
    /// The state of each incident then; `None` until it is read once.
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
            files,
            database,
            settings: settings.clone(),
            read_at: [None, None],
            states: None,
        };
        incidents.moved();
        incidents
    }

    /// The incidents opened, or moved to another state, since the last look, each with its
    /// state. A database that another process holds now is read at the next look.
    fn moved(&mut self) -> BTreeMap<String, String> {
        let nothing = BTreeMap::new();
        let Some(database) = self.database else {
            return nothing;
        };
        let now = self.written();
        if self.states.is_some() && now == self.read_at {
            return nothing;
        }
        let Ok(states) = incident_states(database, &self.settings) else {
            return nothing;
        };
        self.read_at = now;
        let before = self.states.replace(states.clone());
        let Some(before) = before else {
            return nothing;
        };
        states
            .into_iter()
            .filter(|(id, state)| before.get(id) != Some(state))
            .collect()
    }

    /// The database and its write-ahead log as they are now.
    fn written(&self) -> [Option<Entry>; 2] {
        let database = self.settings.database();
        let mut log = database.clone().into_os_string();
        log.push(".wal");
        [
            self.files.entry(&database).ok(),
            self.files.entry(Path::new(&log)).ok(),
        ]
    }
}
