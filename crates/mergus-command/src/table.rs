//! Every command and the arguments it accepts, defined once: the parser of [`crate::args`]
//! reads them and `mergus schema` prints them (MG-REQ-0263, MG-REQ-1348).
// size: every command and its arguments are defined once, here (MG-REQ-0263, MG-REQ-1348)

/// The positional argument: the table audited.
pub const TABLE: &str = "table";

/// The option that gives the time, RFC 3339 with an offset (MG-REQ-1123.1).
pub const AT: &str = "--at";

/// The positional argument: a model, with `.<column>` for one column (MG-REQ-1122.1).
pub const TARGET: &str = "target";

/// The flag that walks to the inputs.
pub const UPSTREAM: &str = "--upstream";

/// The flag that walks to the outputs.
pub const DOWNSTREAM: &str = "--downstream";

/// The flag that adds the demo's sample project (MG-REQ-1302).
pub const DEMO: &str = "--demo";

/// The option that asks for events on standard output.
pub const JSON: &str = "--json";

/// The option that shows only errors.
pub const QUIET: &str = "--quiet";

/// The option that adds a line per stage.
pub const VERBOSE: &str = "--verbose";

/// The option that lists the files a command would write and writes none (MG-REQ-1350.3).
pub const DRY_RUN: &str = "--dry-run";

/// The flag of `fmt` that fails when a file would change, and writes none (MG-REQ-0699.3).
pub const CHECK: &str = "--check";

/// The option that removes models from a selection (MG-REQ-1305).
pub const EXCLUDE: &str = "--exclude";

/// The option that sets `max_parallel` (MG-REQ-1351).
pub const MAX_PARALLEL: &str = "--max-parallel";

/// The option that names the source whose indexes `doctor` checks (MG-REQ-0431).
pub const SOURCE: &str = "--source";

/// The option that selects the environment of a command that reads `project.toml`
/// (MG-REQ-1206.3).
pub const ENV: &str = "--env";

/// The option that names the `project.toml` of the project a command reads (MG-REQ-1354.2).
pub const PROJECT_FILE: &str = "--project-file";

/// The flag of `migrate` that rewrites the project's files instead of its state
/// (MG-REQ-1554).
pub const FILES: &str = "--project";

/// The copy `backup verify` checks (MG-REQ-1551).
pub const DIRECTORY: &str = "directory";

/// The option that makes a command that changes state idempotent (MG-REQ-1313).
pub const IDEMPOTENCY_KEY: &str = "--idempotency-key";

/// The flag of `run` that publishes despite the schema gate (MG-REQ-0233).
pub const FORCE_SCHEMA: &str = "--force-schema";

/// The option of `run` that gives why `--force-schema` is used (MG-REQ-0233).
pub const REASON: &str = "--reason";

/// The run limits of MG-REQ-0710.1 and MG-REQ-0718.1.
pub const LIMITS: [&str; 3] = [
    "--max-wall-time",
    "--max-rows-written",
    "--max-bytes-scanned",
];

/// The option of `run` and `backfill` that tells how many retries follow the run
/// (MG-REQ-0736.2): an integer from 0.
pub const RETRIES_LEFT: &str = "--retries-left";

/// The model a backfill recomputes, and its first and last dates (MG-REQ-0657).
pub const MODEL: &str = "model";
/// The step `preview` shows, how many of its rows, and how many it skips before them
/// (MG-REQ-0680).
pub const STEP: &str = "--step";
/// The most rows `preview` shows: an integer from 0.
pub const LIMIT: &str = "--limit";
/// The rows `preview` skips before the first one it shows: an integer from 0.
pub const OFFSET: &str = "--offset";
/// Another value of a project parameter, `<name>=<value>` (MG-REQ-0697).
pub const PARAM: &str = "--param";
/// The flag of `ls` that lists the parameters (MG-REQ-0698).
pub const PARAMETERS: &str = "--parameters";
/// What `--parameters`, which lists every parameter whatever the models selected, excludes.
pub const LISTED_ALONE: [(&str, &str); 2] = [(PARAMETERS, SELECTION), (PARAMETERS, EXCLUDE)];
/// The first date of a backfill.
pub const FROM: &str = "--from";
/// The last date of a backfill.
pub const TO: &str = "--to";

/// The environment `diff` compares from, and the one it compares to (MG-REQ-1221.1).
pub const FROM_ENV: &str = "from";
/// The environment `diff` compares to.
pub const TO_ENV: &str = "to";

/// The environment `promote` promotes (MG-REQ-1222).
pub const SOURCE_ENV: &str = "environment";
/// The environment `promote` promotes to: only `prod` (MG-REQ-1222.1).
pub const TARGET_ENV: &str = "--to";

/// The flag of an irreversible command that does not ask for confirmation (MG-REQ-1307.5).
pub const YES: &str = "--yes";

/// The run whose status `run status` shows (MG-REQ-1316.1).
pub const RUN_ID: &str = "run_id";
/// The flag of `run status` that waits for the end of the run (MG-REQ-1316.6).
pub const WAIT: &str = "--wait";
/// How long `run status --wait` waits (MG-REQ-1316.6).
pub const TIMEOUT: &str = "--timeout";

/// The flag of `migrate` that restores the newest backup of the state (MG-REQ-1553.3).
pub const RESTORE: &str = "--rollback";

/// The port `ui` listens on (MG-REQ-1430.1).
pub const PORT: &str = "--port";
/// The flag of `ui` that opens no browser (MG-REQ-1430.1).
pub const NO_OPEN: &str = "--no-open";
/// The language `ui` shows first.
pub const LANG: &str = "--lang";
/// The flag of `ui` that prints the manifest of the pieces of the interface (MG-REQ-1440).
pub const MANIFEST: &str = "--manifest";
/// The address where a host reaches the API, in that manifest (MG-REQ-1440).
pub const BASE: &str = "--base";
/// The languages of the interface: the folders of `locales/`.
pub const LANGUAGES: [&str; 2] = ["en", "es"];
/// What `--manifest`, which starts no server, excludes.
pub const PRINTED_ALONE: [(&str, &str); 3] =
    [(MANIFEST, PORT), (MANIFEST, NO_OPEN), (MANIFEST, LANG)];

/// The positional words of a selection (MG-REQ-1305).
pub const SELECTION: &str = "selection";

/// The exit codes every command may end with: success, a project error, an internal error.
const EXIT_CODES: [u8; 3] = [0, 1, 10];

/// The exit codes of `run` and `backfill`, 7 when cancelled (MG-REQ-0710.2).
const RUN_EXIT_CODES: [u8; 5] = [0, 1, 6, 7, 10];

/// The exit codes of `promote`: those of the run it may start (MG-REQ-1222.3), a store that
/// cannot be read (3) and `prod` moving during it (4).
const PROMOTE_EXIT_CODES: [u8; 7] = [0, 1, 3, 4, 6, 7, 10];

/// The exit codes of `rollback`: a store that cannot be read (3) and the pointer moving
/// during it (4) (MG-REQ-1226.6).
const ROLLBACK_EXIT_CODES: [u8; 5] = [0, 1, 3, 4, 10];

/// The exit codes of `run status`: the ops database busy (3) and Ctrl-C while waiting (7)
/// (MG-REQ-1316.1).
const RUN_STATUS_EXIT_CODES: [u8; 5] = [0, 1, 3, 7, 10];

/// The exit codes of `schedule`: 7 after a second Ctrl-C or a termination signal
/// (MG-REQ-0748.6).
const SCHEDULE_EXIT_CODES: [u8; 4] = [0, 1, 7, 10];

/// The exit codes of `audit verify` and `backup verify`: 6 when a chain breaks
/// (MG-REQ-1054.4) or the copied project is not valid (MG-REQ-1551.4).
const AUDIT_EXIT_CODES: [u8; 4] = [0, 1, 6, 10];

/// A command the binary runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// `mergus add source` (MG-REQ-1304).
    AddSource,
    /// `mergus audit <table> --at <time>` (MG-REQ-1123).
    Audit,
    /// `mergus audit verify` (MG-REQ-1054).
    AuditVerify,
    /// `mergus backfill` (MG-REQ-0710, MG-REQ-0657).
    Backfill,
    /// `mergus backup verify` (MG-REQ-1551).
    BackupVerify,
    /// `mergus dev` (MG-REQ-1308).
    Dev,
    /// `mergus diff` (MG-REQ-1221).
    Diff,
    /// `mergus doctor` (MG-REQ-1004).
    Doctor,
    /// `mergus explain` (MG-REQ-1310).
    Explain,
    /// `mergus fmt` (MG-REQ-0699).
    Fmt,
    /// `mergus init` (MG-REQ-1301).
    Init,
    /// `mergus lineage` (MG-REQ-1122).
    Lineage,
    /// `mergus ls` (MG-REQ-1305).
    Ls,
    /// `mergus migrate` (MG-REQ-1553).
    Migrate,
    /// `mergus new model` (MG-REQ-1304).
    NewModel,
    /// `mergus plan` (MG-REQ-0746).
    Plan,
    /// `mergus preview` (MG-REQ-0680).
    Preview,
    /// `mergus promote` (MG-REQ-1222).
    Promote,
    /// `mergus python install` (MG-REQ-0683).
    PythonInstall,
    /// `mergus python remove` (MG-REQ-0683).
    PythonRemove,
    /// `mergus python status` (MG-REQ-0683).
    PythonStatus,
    /// `mergus rollback` (MG-REQ-1226).
    Rollback,
    /// `mergus run` (MG-REQ-0710).
    Run,
    /// `mergus run status` (MG-REQ-1316).
    RunStatus,
    /// `mergus schedule` (MG-REQ-0748).
    Schedule,
    /// `mergus schedule pause` (MG-REQ-0750.2).
    SchedulePause,
    /// `mergus schedule resume` (MG-REQ-0750.2).
    ScheduleResume,
    /// `mergus schedule status` (MG-REQ-0750.1).
    ScheduleStatus,
    /// `mergus schema` (MG-REQ-0263).
    Schema,
    /// `mergus secret set` (MG-REQ-1007).
    SecretSet,
    /// `mergus status` (MG-REQ-1121).
    Status,
    /// `mergus ui` (MG-REQ-1430).
    Ui,
    /// `mergus validate` (MG-REQ-1345).
    Validate,
    /// `mergus why` (MG-REQ-0740).
    Why,
}

/// Every command, sorted by name (MG-REQ-1348).
pub const ALL: [Command; 34] = [
    Command::AddSource,
    Command::Audit,
    Command::AuditVerify,
    Command::Backfill,
    Command::BackupVerify,
    Command::Dev,
    Command::Diff,
    Command::Doctor,
    Command::Explain,
    Command::Fmt,
    Command::Init,
    Command::Lineage,
    Command::Ls,
    Command::Migrate,
    Command::NewModel,
    Command::Plan,
    Command::Preview,
    Command::Promote,
    Command::PythonInstall,
    Command::PythonRemove,
    Command::PythonStatus,
    Command::Rollback,
    Command::Run,
    Command::RunStatus,
    Command::Schedule,
    Command::SchedulePause,
    Command::ScheduleResume,
    Command::ScheduleStatus,
    Command::Schema,
    Command::SecretSet,
    Command::Status,
    Command::Ui,
    Command::Validate,
    Command::Why,
];

/// The names of every command, sorted.
pub const NAMES: [&str; 34] = [
    "add source",
    "audit",
    "audit verify",
    "backfill",
    "backup verify",
    "dev",
    "diff",
    "doctor",
    "explain",
    "fmt",
    "init",
    "lineage",
    "ls",
    "migrate",
    "new model",
    "plan",
    "preview",
    "promote",
    "python install",
    "python remove",
    "python status",
    "rollback",
    "run",
    "run status",
    "schedule",
    "schedule pause",
    "schedule resume",
    "schedule status",
    "schema",
    "secret set",
    "status",
    "ui",
    "validate",
    "why",
];

/// How an argument is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A word without dashes, by position.
    Positional,
    /// `--name value` or `--name=value`.
    Option,
    /// `--name`, without a value.
    Flag,
}

/// The type of the value of an argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// Any text.
    String,
    /// An integer.
    Integer,
    /// A selector of MG-REQ-1305.
    Selection,
    /// A flag.
    Boolean,
}

/// One argument a command accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argument {
    /// The name: `--name` for an option or a flag, the bare word for a positional argument.
    pub name: &'static str,
    /// How it is given.
    pub kind: Kind,
    /// The type of its value.
    pub r#type: Type,
    /// Whether the command needs it.
    pub required: bool,
    /// Whether the argument may be given more than once.
    pub repeatable: bool,
    /// The value used when the argument is not given.
    pub default: Option<&'static str>,
    /// The only values allowed; empty when any value is.
    pub values: &'static [&'static str],
}

const fn flag(name: &'static str) -> Argument {
    Argument {
        name,
        kind: Kind::Flag,
        r#type: Type::Boolean,
        required: false,
        repeatable: false,
        default: None,
        values: &[],
    }
}

const fn option(name: &'static str, default: Option<&'static str>) -> Argument {
    Argument {
        name,
        kind: Kind::Option,
        r#type: Type::String,
        required: false,
        repeatable: false,
        default,
        values: &[],
    }
}

const fn positional(name: &'static str, required: bool) -> Argument {
    Argument {
        name,
        kind: Kind::Positional,
        r#type: Type::String,
        required,
        repeatable: false,
        default: None,
        values: &[],
    }
}

/// The options every command accepts (MG-REQ-0260, MG-REQ-1347).
const GLOBAL: [Argument; 3] = [flag(JSON), flag(QUIET), flag(VERBOSE)];

/// The environment, `prod` by default (MG-REQ-1206.3).
const ENVIRONMENT: Argument = option(ENV, Some(mergus_project::PROD));

/// The `project.toml` to read instead of finding one (MG-REQ-1354.2).
const PROJECT: Argument = option(PROJECT_FILE, None);

/// The profiles `init` offers in phase 0.2 (MG-REQ-1349.1).
pub const PROFILES: [&str; 1] = ["local"];

/// The idempotency key of a command that changes state (MG-REQ-1313).
const KEY: Argument = option(IDEMPOTENCY_KEY, None);

const ADD_SOURCE: [Argument; 7] = [
    positional("name", true),
    flag(DRY_RUN),
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The table audited, the time, required, and the environment whose pointer is read
/// (MG-REQ-1123.1).
const AUDIT: [Argument; 7] = [
    positional(TABLE, true),
    Argument {
        required: true,
        ..option(AT, None)
    },
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The environment whose manifest chain `audit verify` walks (MG-REQ-1054.3).
const AUDIT_VERIFY: [Argument; 5] = [ENVIRONMENT, PROJECT, GLOBAL[0], GLOBAL[1], GLOBAL[2]];

/// The two environments whose current manifests `diff` compares (MG-REQ-1221.1).
const DIFF: [Argument; 6] = [
    positional(FROM_ENV, true),
    positional(TO_ENV, true),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const DOCTOR: [Argument; 6] = [
    option(SOURCE, None),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const EXPLAIN: [Argument; 6] = [
    positional("argument", true),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// `--check`, which fails when a file would change, and `--dry-run`; neither writes
/// (MG-REQ-0699.3).
const FMT: [Argument; 6] = [
    flag(CHECK),
    flag(DRY_RUN),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The words of a selection, each a union member (MG-REQ-1305).
const SELECTED: Argument = Argument {
    r#type: Type::Selection,
    repeatable: true,
    ..positional(SELECTION, false)
};

/// The models to leave out of a selection (MG-REQ-1305).
const EXCLUDED: Argument = Argument {
    r#type: Type::Selection,
    ..option(EXCLUDE, None)
};

const LS: [Argument; 8] = [
    SELECTED,
    EXCLUDED,
    flag(PARAMETERS),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// `--rollback`, `--dry-run`, which writes nothing, and `--yes` (MG-REQ-1553).
const MIGRATE: [Argument; 8] = [
    flag(FILES),
    flag(RESTORE),
    flag(DRY_RUN),
    flag(YES),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const BACKUP_VERIFY: [Argument; 4] = [positional(DIRECTORY, true), GLOBAL[0], GLOBAL[1], GLOBAL[2]];

/// `argument`, with integer values.
const fn integer(argument: Argument) -> Argument {
    Argument {
        r#type: Type::Integer,
        ..argument
    }
}

const PARALLEL: Argument = integer(option(MAX_PARALLEL, Some("4")));

const PLAN: [Argument; 8] = [
    SELECTED,
    EXCLUDED,
    PARALLEL,
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// `--param <name>=<value>`, any number of times, only where nothing is published
/// (MG-REQ-0697).
const PARAMETER: Argument = Argument {
    repeatable: true,
    ..option(PARAM, None)
};

const PREVIEW: [Argument; 10] = [
    positional(MODEL, true),
    option(STEP, None),
    integer(option(LIMIT, Some("100"))),
    integer(option(OFFSET, Some("0"))),
    PARAMETER,
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The run limits (MG-REQ-0718.1): a wall time is a string, rows and bytes are integers.
const WALL_TIME: Argument = option(LIMITS[0], None);
const ROWS_WRITTEN: Argument = integer(option(LIMITS[1], None));
const BYTES_SCANNED: Argument = integer(option(LIMITS[2], None));
/// The retries that follow a run (MG-REQ-0736.2).
const RETRIES: Argument = integer(option(RETRIES_LEFT, None));

/// What `run` and `backfill` share with `plan`, then the limits and the key (MG-REQ-0710.1),
/// then the retries that follow it (MG-REQ-0736.2), then what only `run` takes: forcing the
/// schema gate (MG-REQ-0233.1).
const RUN: [Argument; 15] = [
    SELECTED,
    EXCLUDED,
    PARALLEL,
    WALL_TIME,
    ROWS_WRITTEN,
    BYTES_SCANNED,
    ENVIRONMENT,
    KEY,
    RETRIES,
    flag(FORCE_SCHEMA),
    option(REASON, None),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const BACKFILL: [Argument; 14] = [
    positional(MODEL, true),
    Argument {
        required: true,
        ..option(FROM, None)
    },
    option(TO, None),
    PARALLEL,
    WALL_TIME,
    ROWS_WRITTEN,
    BYTES_SCANNED,
    ENVIRONMENT,
    KEY,
    RETRIES,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The environment promoted, the one it is promoted to, `--dry-run`, which changes
/// nothing (MG-REQ-1222), and `--yes`, which does not ask (MG-REQ-1307.5).
const PROMOTE: [Argument; 9] = [
    positional(SOURCE_ENV, true),
    Argument {
        required: true,
        ..option(TARGET_ENV, None)
    },
    flag(DRY_RUN),
    flag(YES),
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The environment rolled back, `--dry-run`, which changes nothing (MG-REQ-1226.5,
/// MG-REQ-1226.6), and `--yes`, which does not ask (MG-REQ-1307.5).
const ROLLBACK: [Argument; 8] = [
    positional(SOURCE_ENV, true),
    flag(DRY_RUN),
    flag(YES),
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The run whose status is shown, whether to wait for its end and for how long, and the
/// environment, which is validated and filters nothing (MG-REQ-1316.1, MG-REQ-1316.2).
const RUN_STATUS: [Argument; 8] = [
    positional(RUN_ID, true),
    flag(WAIT),
    option(TIMEOUT, Some("10m")),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const INIT: [Argument; 10] = [
    option("--name", None),
    Argument {
        values: &PROFILES,
        ..option("--profile", Some(PROFILES[0]))
    },
    option("--location", Some("gold")),
    flag(DEMO),
    flag(YES),
    flag(DRY_RUN),
    KEY,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const NEW_MODEL: [Argument; 10] = [
    positional("name", true),
    flag("--sql"),
    flag("--py"),
    option("--gold", None),
    flag(DRY_RUN),
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const VALIDATE: [Argument; 5] = [ENVIRONMENT, PROJECT, GLOBAL[0], GLOBAL[1], GLOBAL[2]];

/// `python status`, `python install` and `python remove` (MG-REQ-0683).
const PYTHON: [Argument; 5] = [ENVIRONMENT, PROJECT, GLOBAL[0], GLOBAL[1], GLOBAL[2]];

/// The environment scheduled, `prod` by default (MG-REQ-0748.1): `schedule` and
/// `schedule status`.
const SCHEDULE: [Argument; 5] = [ENVIRONMENT, PROJECT, GLOBAL[0], GLOBAL[1], GLOBAL[2]];

/// `schedule pause` and `schedule resume` change the state, once per key (MG-REQ-0750.2).
const SCHEDULE_CHANGE: [Argument; 6] = [ENVIRONMENT, KEY, PROJECT, GLOBAL[0], GLOBAL[1], GLOBAL[2]];

/// The model `why` explains, and its environment (MG-REQ-0740).
const WHY: [Argument; 6] = [
    positional(MODEL, true),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The environment `dev` works on (MG-REQ-1308.1).
const DEV: [Argument; 6] = [
    PARAMETER,
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The environment whose current manifest `status` reads (MG-REQ-1121.1).
const STATUS: [Argument; 5] = [ENVIRONMENT, PROJECT, GLOBAL[0], GLOBAL[1], GLOBAL[2]];

/// The model or column whose lineage is walked, exactly one direction, and the environment
/// whose current manifest is read (MG-REQ-1122.1).
const LINEAGE: [Argument; 8] = [
    positional(TARGET, true),
    flag(UPSTREAM),
    flag(DOWNSTREAM),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The server, or with `--manifest` the pieces of the interface (MG-REQ-1430, MG-REQ-1440).
const UI: [Argument; 10] = [
    integer(option(PORT, None)),
    flag(NO_OPEN),
    Argument {
        values: &LANGUAGES,
        ..option(LANG, None)
    },
    flag(MANIFEST),
    option(BASE, None),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

/// The value is read from standard input, never taken as an argument (MG-REQ-1007).
const SECRET_SET: [Argument; 6] = [
    positional("name", true),
    flag(DRY_RUN),
    KEY,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

const SCHEMA: [Argument; 5] = [
    Argument {
        values: &NAMES,
        ..positional("command", false)
    },
    flag("--all"),
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
];

impl Command {
    /// The command named `name`, as `run_started` names it: its words separated by one space.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_command::Command;
    ///
    /// assert_eq!(Command::named("run status"), Some(Command::RunStatus));
    /// assert_eq!(Command::named("runn"), None);
    /// ```
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        ALL.into_iter().find(|command| command.name() == name)
    }

    /// The name of the command, as typed, its words separated by one space.
    pub fn name(self) -> &'static str {
        let index = ALL.iter().position(|command| *command == self);
        index
            .and_then(|index| NAMES.get(index))
            .copied()
            .unwrap_or_default()
    }

    /// What the command does, in one sentence.
    // size: one sentence per command, in one table
    pub fn summary(self) -> &'static str {
        match self {
            Self::AddSource => "Create a source file that references its connection as a secret.",
            Self::Audit => {
                "Show the manifest, version, quality and source loads a table had at a time."
            }
            Self::AuditVerify => {
                "Verify the hash chains of the audit log and of the manifests of an environment."
            }
            Self::Backfill => "Recompute the periods of a model in a date range.",
            Self::BackupVerify => {
                "Check a copy of the project and its stores made while nothing was running."
            }
            Self::Dev => {
                "Watch the project: after each save, check it and show the rows of the saved models; publish nothing."
            }
            Self::Diff => {
                "Compare the current manifests of two environments: models, schema, schema gate, rows, tests and cost."
            }
            Self::Doctor => {
                "Show the origin of each setting and where each secret reference resolves, never its value; with `--source`, check the indexes of that source."
            }
            Self::Explain => "Explain an error code, or a model and its effective options.",
            Self::Fmt => "Write every SQL model of the project in its one canonical form.",
            Self::Init => "Create a project in the current folder.",
            Self::Lineage => {
                "Show the lineage of a model or a column, with the version each node came from."
            }
            Self::Ls => {
                "List the selected models and why each one is selected; with `--parameters`, the parameters a step may use."
            }
            Self::Migrate => {
                "Migrate the state to this binary's version, or roll it back; with `--project`, rewrite deprecated forms in the project's files."
            }
            Self::NewModel => "Create a model file with a minimal example.",
            Self::Plan => "Write the plan of the selected models; execute nothing.",
            Self::Preview => {
                "Show the rows of a step of a model, computed in work on all the rows of its inputs; publish nothing."
            }
            Self::Promote => {
                "Point `prod` to the current manifest of an environment that writes to the `prod` store."
            }
            Self::PythonInstall => {
                "Create the managed Python environment of the Polars steps, so that later work needs no network."
            }
            Self::PythonRemove => "Delete the managed Python environment and the downloaded `uv`.",
            Self::PythonStatus => {
                "Show the managed Python environment: its path, its versions, its size and the models that need it."
            }
            Self::Rollback => "Move an environment back to its previous manifest.",
            Self::Run => "Compute the selected models, test them and publish their gold tables.",
            Self::RunStatus => "Show how a run goes, or wait for its end.",
            Self::Schedule => {
                "Run the schedule of an environment: start its runs when data must be fresh or a trigger fires."
            }
            Self::SchedulePause => "Stop starting scheduled runs until `schedule resume`.",
            Self::ScheduleResume => {
                "Start scheduled runs again after a pause or the emergency brake."
            }
            Self::ScheduleStatus => "Show what the schedule will do next and why.",
            Self::Schema => "Print the description of a command, or of every command, in JSON.",
            Self::SecretSet => "Store a secret read from standard input in the keychain.",
            Self::Status => {
                "Show each table of the current manifest as healthy, warning or failing, with why."
            }
            Self::Ui => {
                "Serve the interface of the project in a browser until Ctrl-C; whoever opens its address can see and do everything, as you."
            }
            Self::Validate => "Check the layout and the configuration of the project.",
            Self::Why => {
                "Explain the last decision about a model: ran, skipped, failed or waiting, and why."
            }
        }
    }

    // size: one sentence per argument, in one table
    /// What the argument `name` of the command is for, in one sentence; empty for a name it
    /// does not accept (MG-REQ-1356).
    pub fn purpose(self, name: &str) -> &'static str {
        let [wall_time, rows, bytes] = LIMITS;
        match (self, name) {
            _ if name == wall_time => "Stop the run after this time, such as `30m` or `2h`.",
            _ if name == rows => "Stop the run when it writes more rows.",
            _ if name == bytes => "Stop the run when it scans more bytes of raw.",
            (Self::Promote, TARGET_ENV) => "The environment promoted to.",
            (Self::AddSource, "name") => "The name of the source.",
            (Self::NewModel, "name") => "The name of the model.",
            (Self::SecretSet, "name") => "The name of the secret.",
            (Self::Promote, SOURCE_ENV) => "The environment whose manifest `prod` gets.",
            (Self::Rollback, SOURCE_ENV) => "The environment to move back.",
            (Self::Migrate, FILES) => {
                "Rewrite the deprecated forms in the project's files instead of the state."
            }
            (Self::Migrate, RESTORE) => "Restore the newest backup of the state.",
            (Self::Preview, LIMIT) => "The most rows to show.",
            (Self::Ui, ENV) => "The environment to show first.",
            (Self::Ui, JSON) => "Print the address in JSON.",
            (_, PORT) => "The port to listen on, on this computer only; a free one by default.",
            (_, NO_OPEN) => "Open no browser.",
            (_, LANG) => "The language to show first.",
            (_, MANIFEST) => "Print the pieces of the interface, for a host; needs `--base`.",
            (_, BASE) => "The `https` address where the host reaches the API.",
            (_, "--all") => "Print every command.",
            (_, "--gold") => "The gold schema to publish the model in.",
            (_, "--location") => "The folder or the prefix of gold.",
            (_, "--name") => "The name of the project; the folder's by default.",
            (_, "--profile") => "Where the zones are stored.",
            (_, "--py") => "Write a Polars model.",
            (_, "--sql") => "Write a SQL model, as without it.",
            (_, "argument") => "An error code, or the name of a model.",
            (_, "command") => "The name of a command.",
            (_, CHECK) => "Fail when a file would change; write nothing.",
            (_, DIRECTORY) => "The folder of the copy.",
            (_, DRY_RUN) => "Show what would change; write nothing.",
            (_, ENV) => "The environment to work on.",
            (_, EXCLUDE) => "The models to leave out of the selection.",
            (_, FORCE_SCHEMA) => "Publish despite the schema gate; needs `--reason`.",
            (_, FROM) => "The first date to compute, `YYYY-MM-DD`.",
            (_, FROM_ENV) => "The environment to compare from.",
            (_, IDEMPOTENCY_KEY) => "Run at most once for this key and these arguments.",
            (_, JSON) => "Print events in JSON.",
            (_, MAX_PARALLEL) => "The most steps to run at the same time.",
            (_, MODEL) => "The name of the model.",
            (_, OFFSET) => "The rows to skip before the first one shown.",
            (_, PARAM) => "Another value of a parameter of the project, `<name>=<value>`.",
            (_, PARAMETERS) => "List the parameters a step may use instead of the models.",
            (_, PROJECT_FILE) => "The `project.toml` to use instead of the one found from here.",
            (_, QUIET) => "Show only errors.",
            (_, REASON) => "Why the schema gate is forced.",
            (_, RETRIES_LEFT) => "The retries that follow this run.",
            (_, RUN_ID) => "The run to show.",
            (_, SELECTION) => {
                "The models to select: names, `tag:<tag>`, `path:<path>`; all by default."
            }
            (_, SOURCE) => "The source whose indexes to check.",
            (_, STEP) => "The step to show; the last one by default.",
            (_, TIMEOUT) => "How long to wait, such as `30s`, `10m` or `2h`.",
            (_, TO) => "The last date to compute, `YYYY-MM-DD`.",
            (_, TO_ENV) => "The environment to compare to.",
            (_, VERBOSE) => "Add a line per stage.",
            (_, WAIT) => "Wait for the end of the run.",
            (_, YES) => "Do not ask for confirmation.",
            (_, AT) => "The time to audit, with its offset, such as `2026-01-31T23:59:59Z`.",
            (_, TABLE) => "The published table, `gold.<schema>.<table>`.",
            (_, DEMO) => "Add a small source and models that run.",
            (_, DOWNSTREAM) => "Show what is computed from it.",
            (_, TARGET) => "A model, or `<model>.<column>`.",
            (_, UPSTREAM) => "Show what it is computed from.",
            _ => "",
        }
    }

    /// Every argument the command accepts, positional arguments first.
    pub fn arguments(self) -> &'static [Argument] {
        match self {
            Self::AddSource => &ADD_SOURCE,
            Self::Audit => &AUDIT,
            Self::AuditVerify => &AUDIT_VERIFY,
            Self::Backfill => &BACKFILL,
            Self::Dev => &DEV,
            Self::Diff => &DIFF,
            Self::Doctor => &DOCTOR,
            Self::Explain => &EXPLAIN,
            Self::Fmt => &FMT,
            Self::Init => &INIT,
            Self::Lineage => &LINEAGE,
            Self::Ls => &LS,
            Self::BackupVerify => &BACKUP_VERIFY,
            Self::Migrate => &MIGRATE,
            Self::NewModel => &NEW_MODEL,
            Self::Plan => &PLAN,
            Self::Preview => &PREVIEW,
            Self::Promote => &PROMOTE,
            Self::PythonInstall | Self::PythonRemove | Self::PythonStatus => &PYTHON,
            Self::Rollback => &ROLLBACK,
            Self::Run => &RUN,
            Self::RunStatus => &RUN_STATUS,
            Self::Schedule | Self::ScheduleStatus => &SCHEDULE,
            Self::SchedulePause | Self::ScheduleResume => &SCHEDULE_CHANGE,
            Self::Schema => &SCHEMA,
            Self::SecretSet => &SECRET_SET,
            Self::Status => &STATUS,
            Self::Ui => &UI,
            Self::Validate => &VALIDATE,
            Self::Why => &WHY,
        }
    }

    /// The exit codes the command may end with.
    pub fn exit_codes(self) -> &'static [u8] {
        match self {
            Self::Run | Self::Backfill => &RUN_EXIT_CODES,
            Self::AuditVerify | Self::BackupVerify => &AUDIT_EXIT_CODES,
            Self::Promote => &PROMOTE_EXIT_CODES,
            Self::Rollback => &ROLLBACK_EXIT_CODES,
            Self::RunStatus => &RUN_STATUS_EXIT_CODES,
            Self::Schedule => &SCHEDULE_EXIT_CODES,
            _ => &EXIT_CODES,
        }
    }

    /// Whether `--json` makes the command print events; `schema` prints its document alone
    /// (MG-REQ-0261.1).
    pub fn json(self) -> bool {
        self != Self::Schema
    }

    /// Whether the command writes a journal and is in `ops.runs`: `run`, `backfill`
    /// (MG-REQ-1102.1), `promote` (MG-REQ-1222.4) and `rollback` (MG-REQ-1226.6).
    pub fn journals(self) -> bool {
        matches!(
            self,
            Self::Run | Self::Backfill | Self::Promote | Self::Rollback
        )
    }

    /// Whether the command reads and parses each file of the project once: `validate`, `ls` and
    /// `plan` (MG-REQ-1355.1). The scheduler does so at each of its turns.
    pub fn reads_project_once(self) -> bool {
        matches!(self, Self::Validate | Self::Ls | Self::Plan)
    }

    /// Whether the command opens the ops database, a pending record or a catalog store, so
    /// that the state version is checked before it runs (MG-REQ-1541.2); `schema`,
    /// `validate`, `explain`, `migrate` and the commands that only read or write project
    /// files do not check it.
    pub fn needs_state(self) -> bool {
        matches!(
            self,
            Self::Audit
                | Self::AuditVerify
                | Self::Backfill
                | Self::Dev
                | Self::Diff
                | Self::Lineage
                | Self::Plan
                | Self::Preview
                | Self::Promote
                | Self::Rollback
                | Self::Run
                | Self::RunStatus
                | Self::Status
                | Self::Ui
                | Self::Why
        ) || self.schedules()
    }

    /// Whether the command may write to `.mergus/work/` or a catalog root, which it marks
    /// with the state version when they hold no state yet (MG-REQ-1541.1).
    pub fn writes_catalog(self) -> bool {
        matches!(
            self,
            Self::Backfill
                | Self::Dev
                | Self::Preview
                | Self::Promote
                | Self::Rollback
                | Self::Run
                | Self::Ui
        ) || self.schedules()
    }

    /// Whether the command is `schedule` or one of its subcommands (MG-REQ-0748.1).
    pub fn schedules(self) -> bool {
        matches!(
            self,
            Self::Schedule | Self::SchedulePause | Self::ScheduleResume | Self::ScheduleStatus
        )
    }

    /// Whether the command reads `project.toml`, and so takes `--env` (MG-REQ-1206.3).
    pub fn has_environment(self) -> bool {
        self.arguments().iter().any(|argument| argument.name == ENV)
    }

    /// Whether the command accepts `--dry-run`.
    pub fn dry_run(self) -> bool {
        self.arguments()
            .iter()
            .any(|argument| argument.name == DRY_RUN)
    }
}
