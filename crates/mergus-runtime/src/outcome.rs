//! What a command made, as data: an edge shows it in its own form.

use std::path::PathBuf;

use mergus_command::Help;
use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Loaded, Planned, SecretReference, Step, StoreOpen,
};
use mergus_contracts::generated::mergus_plan_v1::Stale;
use mergus_contracts::{Text, ValidDocument};
use serde_json::Value;

/// A value the project works with, and where it comes from (MG-REQ-1309).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// Its name, such as `max_parallel` or `gold.location`.
    pub name: String,
    /// Its value.
    pub value: String,
    /// Where it comes from: a flag, a variable, a file or the default.
    pub origin: Text,
}

/// What a command made.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Outcome {
    /// The contract document of the command: `mergus_status`, `mergus_lineage`,
    /// `mergus_audit_at`, `mergus_diff`, `mergus_rollback`, `mergus_run_status`,
    /// `mergus_schedule`, `mergus_ui` or `mergus_cli`.
    Document(ValidDocument),
    /// The version of Mergus, which `--version` alone asks for (MG-REQ-1354.1), and that of Pauta
    /// that it follows (MG-REQ-0600.1).
    Version {
        /// That of Mergus.
        mergus: &'static str,
        /// That of the format of the declarations.
        pauta: u32,
        /// The commit of Pauta that says what they mean.
        pauta_commit: &'static str,
    },
    /// What the words `--help` or `-h` ask for (MG-REQ-1356): the arguments of a command, or the
    /// list of the commands.
    Help(Help),
    /// What `doctor` found (MG-REQ-1004, MG-REQ-1309); its secrets are also its `result`.
    Examined {
        /// The settings and the storage of the zones, as the environment sees them.
        settings: Vec<Setting>,
        /// Where each secret reference the sources use resolves, sorted by name.
        secrets: Vec<SecretReference>,
    },
    /// What `run_finished` carries as its `result` (MG-REQ-0265).
    Result(Box<CommandResult>),
    /// The plan `plan` or `promote --dry-run` wrote (MG-REQ-0746), beside its `result`.
    Planned {
        /// Its identifier, its file, what its extractions cost and how it stores its columns.
        plan: Box<Planned>,
        /// What each step does and why.
        steps: Vec<Step>,
        /// The skipped models that a run may compute, because it extracts their sources first
        /// (MG-REQ-0711.2).
        extracted_first: Vec<String>,
        /// Each stale model left out, with the selector that includes it (MG-REQ-0717).
        stale_upstream: Vec<Stale>,
        /// One line per model computed that was not asked for, and why (MG-REQ-0717.2).
        joined: Vec<Text>,
    },
    /// What `run` or `backfill` computed and published (MG-REQ-0710.3).
    Ran {
        /// The steps it computed.
        computed: usize,
        /// The steps whose results were current.
        skipped: usize,
        /// The manifest it published; `None` when the results stay as candidates in work.
        manifest_id: Option<String>,
    },
    /// The tables of raw that `load` loaded, or with `--dry-run` would (MG-REQ-0756.2).
    Loaded(Loaded),
    /// The manifest `promote` moved `prod` to (MG-REQ-1222.4).
    Promoted {
        /// The environment whose tables `prod` points to now.
        environment: String,
        /// The manifest of that environment.
        source_manifest_id: String,
        /// The new manifest of `prod`; `None` with `--dry-run`, which changes nothing.
        manifest_id: Option<String>,
        /// The tables it points to.
        tables: usize,
    },
    /// What `init`, `new model` or `add source` creates, a folder with a `/` at its end,
    /// relative to the root of the project; with `--dry-run`, what it would create.
    Created {
        /// The paths, in the order they are created.
        paths: Vec<String>,
        /// Whether nothing was written.
        dry_run: bool,
    },
    /// The models `fmt` wrote in their canonical form, or would write (MG-REQ-0699).
    Formatted {
        /// Their paths, sorted.
        changed: Vec<String>,
    },
    /// The hash chains `audit verify` found whole (MG-REQ-1054.5).
    ChainsWhole {
        /// The entries of the audit log.
        entries: usize,
        /// The environment whose manifests were walked.
        environment: String,
        /// Its manifests.
        manifests: usize,
    },
    /// The copy `backup verify` found complete (MG-REQ-1551.3).
    BackupWhole {
        /// The directory of the copy.
        directory: PathBuf,
    },
    /// What `catalog move` copied, or with `--dry-run` would (MG-REQ-0535).
    CatalogMoved {
        /// From where to where, and what.
        lines: Vec<Text>,
        /// Where the former catalog and operations are kept; `None` when nothing was moved.
        kept: Option<Vec<String>>,
    },
    /// The catalog `catalog move` was asked for is the one of the project.
    CatalogStays,
    /// What `declare` drafted (MG-REQ-0609).
    Declared {
        /// The declarations that are new, the lines of the others that change, and what is not
        /// known.
        lines: Vec<Text>,
        /// Whether the files were written: not with `--dry-run`, nor when nothing changes.
        written: bool,
    },
    /// What `mv` changed, or with `--dry-run` would (MG-REQ-0387.4, MG-REQ-0390).
    TableRenamed {
        /// The lines that change, and the rows copied.
        lines: Vec<Text>,
        /// The former and the new name, once it is renamed.
        renamed: Option<(String, String)>,
    },
    /// How other programs open the store (MG-REQ-0544.4).
    StoreOpens(StoreOpen),
    /// The `ceyx.ui_manifest` document of the pieces of the interface, whose API is where
    /// `ui --manifest` was told (MG-REQ-1440).
    Pieces(Value),
    /// The schedule `schedule pause` or `schedule resume` changed (MG-REQ-0750.2).
    ScheduleChanged {
        /// The environment scheduled.
        environment: String,
        /// Whether it is paused now.
        paused: bool,
        /// What was wrong with the state it replaced.
        warning: Option<Text>,
    },
}
