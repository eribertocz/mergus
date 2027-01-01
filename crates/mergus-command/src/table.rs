//! Every command and the arguments it accepts, defined once: the parser of [`crate::args`]
//! reads them and `mergus schema` prints them (MG-REQ-0263, MG-REQ-1348).
// size: every command and its arguments are defined once, here (MG-REQ-0263, MG-REQ-1348)

use mergus_contracts::Text;

/// The positional argument: the table audited.
pub const TABLE: &str = "table";

/// The positional argument: the name that a table takes (MG-REQ-0387.4).
pub const NEW_NAME: &str = "new_name";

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
/// The kinds of catalog (MG-REQ-0532.1).
pub const KINDS: [&str; 2] = ["postgres", "sqlite"];
/// The secret of the PostgreSQL that keeps the catalogs (MG-REQ-0538.6).
pub const CATALOG_SECRET: &str = "--catalog-secret";
/// The place of the data (MG-REQ-0538.6).
pub const DATA_PLACE: &str = "--data";
/// The place of what is no table (MG-REQ-0538.6).
pub const FILES_PLACE: &str = "--files";
/// Whether the data is encrypted (MG-REQ-0543).
pub const ENCRYPTED: &str = "--encrypted";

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
pub const PROJECT_FOLDER: &str = "--project";

/// The copy `backup verify` checks (MG-REQ-1551).
pub const DIRECTORY: &str = "directory";

/// The option that makes a command that changes state idempotent (MG-REQ-1313).
pub const IDEMPOTENCY_KEY: &str = "--idempotency-key";

/// The flag of `run` that publishes despite the schema gate (MG-REQ-0233).
pub const FORCE_SCHEMA: &str = "--force-schema";

/// The option of `run` that gives why `--force-schema` or `--without` is used (MG-REQ-0233,
/// MG-REQ-0755.1).
pub const REASON: &str = "--reason";

/// The option of `run` that names a table to go on without (MG-REQ-0755.1).
pub const WITHOUT: &str = "--without";

/// The tables and connections that `load` loads (MG-REQ-0756.2).
pub const LOADED: &str = "loaded";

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
/// The first date of a backfill.
pub const FROM: &str = "--from";
/// The last date of a backfill, and the kind of catalog that `catalog move` goes to
/// (MG-REQ-0535).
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

/// The port `ui` listens on (MG-REQ-1430.1).
pub const PORT: &str = "--port";
/// The flag of `ui` that opens no browser (MG-REQ-1430.1).
pub const NO_OPEN: &str = "--no-open";
/// The language a person reads, or the one `ui` shows first (MG-REQ-1319.1).
pub const LANG: &str = "--lang";
/// The flag of `ui` that prints the manifest of the pieces of the interface (MG-REQ-1440).
pub const MANIFEST: &str = "--manifest";
/// The address where a host reaches the API, in that manifest (MG-REQ-1440).
pub const BASE: &str = "--base";
/// The languages: the folders of `locales/`.
pub const LANGUAGES: [&str; 2] = ["en", "es"];
/// What `--manifest`, which starts no server, excludes.
pub const PRINTED_ALONE: [(&str, &str); 3] =
    [(MANIFEST, PORT), (MANIFEST, NO_OPEN), (MANIFEST, LANG)];

/// The option of `run` that accepts the change of a table that breaks who reads it
/// (MG-REQ-0668.1).
pub const ACCEPT: &str = "--accept";

/// The table or the file that `declare` drafts the declaration of (MG-REQ-0609).
pub const DECLARED: &str = "declared";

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

/// The exit codes of `run status`: operations busy (3) and Ctrl-C while waiting (7)
/// (MG-REQ-1316.1).
const RUN_STATUS_EXIT_CODES: [u8; 5] = [0, 1, 3, 7, 10];

/// The exit codes of `schedule`: 7 after a second Ctrl-C or a termination signal
/// (MG-REQ-0748.6).
const SCHEDULE_EXIT_CODES: [u8; 4] = [0, 1, 7, 10];

/// The exit codes of `test`: 2 when an example is not met (MG-REQ-0660.1), 7 when cancelled.
const TEST_EXIT_CODES: [u8; 5] = [0, 1, 2, 7, 10];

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
    /// `mergus catalog move` (MG-REQ-0535).
    CatalogMove,
    /// `mergus catalog open` (MG-REQ-0544.4).
    CatalogOpen,
    /// `mergus declare` (MG-REQ-0609).
    Declare,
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
    /// `mergus load` (MG-REQ-0756.2).
    Load,
    /// `mergus ls` (MG-REQ-1305).
    Ls,
    /// `mergus mv` (MG-REQ-0387.4, MG-REQ-0390).
    Mv,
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
    /// `mergus test` (MG-REQ-0660.1).
    Test,
    /// `mergus ui` (MG-REQ-1430).
    Ui,
    /// `mergus validate` (MG-REQ-1345).
    Validate,
    /// `mergus versions` (MG-REQ-0552.2).
    Versions,
    /// `mergus why` (MG-REQ-0740).
    Why,
}

/// Every command, sorted by name (MG-REQ-1348).
pub const ALL: [Command; 40] = [
    Command::AddSource,
    Command::Audit,
    Command::AuditVerify,
    Command::Backfill,
    Command::BackupVerify,
    Command::CatalogMove,
    Command::CatalogOpen,
    Command::Declare,
    Command::Dev,
    Command::Diff,
    Command::Doctor,
    Command::Explain,
    Command::Fmt,
    Command::Init,
    Command::Lineage,
    Command::Load,
    Command::Ls,
    Command::Mv,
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
    Command::Test,
    Command::Ui,
    Command::Validate,
    Command::Versions,
    Command::Why,
];

/// The names of every command, sorted.
pub const NAMES: [&str; 40] = [
    "add source",
    "audit",
    "audit verify",
    "backfill",
    "backup verify",
    "catalog move",
    "catalog open",
    "declare",
    "dev",
    "diff",
    "doctor",
    "explain",
    "fmt",
    "init",
    "lineage",
    "load",
    "ls",
    "mv",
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
    "test",
    "ui",
    "validate",
    "versions",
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

/// The options every command accepts (MG-REQ-0260, MG-REQ-1347, MG-REQ-1319).
const GLOBAL: [Argument; 4] = [
    flag(JSON),
    flag(QUIET),
    flag(VERBOSE),
    Argument {
        values: &LANGUAGES,
        ..option(LANG, None)
    },
];

/// The environment, `prod` by default (MG-REQ-1206.3).
const ENVIRONMENT: Argument = option(ENV, Some(mergus_project::PROD));

/// The `project.toml` to read instead of finding one (MG-REQ-1354.2).
const PROJECT: Argument = option(PROJECT_FOLDER, None);

/// The values of `--encrypted`: the one proposed for data and catalogs in different places, then
/// the one for both together (MG-REQ-0543.1).
pub const BOOLEANS: [&str; 2] = ["true", "false"];

/// The idempotency key of a command that changes state (MG-REQ-1313).
const KEY: Argument = option(IDEMPOTENCY_KEY, None);

const ADD_SOURCE: [Argument; 8] = [
    positional("name", true),
    flag(DRY_RUN),
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The table audited, the time, required, and the environment whose pointer is read
/// (MG-REQ-1123.1).
const AUDIT: [Argument; 8] = [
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
    GLOBAL[3],
];

/// The environment whose manifest chain `audit verify` walks (MG-REQ-1054.3).
const AUDIT_VERIFY: [Argument; 6] = [
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The two environments whose current manifests `diff` compares (MG-REQ-1221.1).
const DIFF: [Argument; 7] = [
    positional(FROM_ENV, true),
    positional(TO_ENV, true),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const DOCTOR: [Argument; 7] = [
    option(SOURCE, None),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const EXPLAIN: [Argument; 7] = [
    positional("argument", true),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// `--check`, which fails when a file would change, and `--dry-run`; neither writes
/// (MG-REQ-0699.3).
const FMT: [Argument; 7] = [
    flag(CHECK),
    flag(DRY_RUN),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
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

/// The tables and connections to load, all without one, and `--dry-run`, which loads nothing
/// (MG-REQ-0756.2).
const LOAD: [Argument; 9] = [
    Argument {
        repeatable: true,
        ..positional(LOADED, false)
    },
    flag(DRY_RUN),
    ENVIRONMENT,
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The table whose versions are listed, all of them without one, and how many (MG-REQ-0552.2).
const VERSIONS: [Argument; 8] = [
    positional(TABLE, false),
    integer(option(LIMIT, Some("20"))),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const LS: [Argument; 8] = [
    SELECTED,
    EXCLUDED,
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The models whose examples are tried, all without one (MG-REQ-0660.1).
const TEST: [Argument; 8] = [
    SELECTED,
    EXCLUDED,
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The table, or the file with its code, whose declaration is drafted, `--dry-run`, which writes
/// nothing, and `--yes`, which does not ask (MG-REQ-0609).
const DECLARE: [Argument; 9] = [
    positional(DECLARED, true),
    flag(DRY_RUN),
    flag(YES),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const CATALOG_MOVE: [Argument; 9] = [
    Argument {
        values: &KINDS,
        required: true,
        ..option(TO, None)
    },
    option(CATALOG_SECRET, None),
    flag(DRY_RUN),
    flag(YES),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const MV: [Argument; 9] = [
    positional(TABLE, true),
    positional(NEW_NAME, true),
    flag(DRY_RUN),
    flag(YES),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const CATALOG_OPEN: [Argument; 6] = [
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const BACKUP_VERIFY: [Argument; 5] = [
    positional(DIRECTORY, true),
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// `argument`, with integer values.
const fn integer(argument: Argument) -> Argument {
    Argument {
        r#type: Type::Integer,
        ..argument
    }
}

const PARALLEL: Argument = integer(option(MAX_PARALLEL, Some("4")));

const PLAN: [Argument; 9] = [
    SELECTED,
    EXCLUDED,
    PARALLEL,
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const PREVIEW: [Argument; 11] = [
    positional(MODEL, true),
    option(STEP, None),
    option(AT, None),
    integer(option(LIMIT, Some("100"))),
    integer(option(OFFSET, Some("0"))),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The run limits (MG-REQ-0718.1): a wall time is a string, rows and bytes are integers.
const WALL_TIME: Argument = option(LIMITS[0], None);
const ROWS_WRITTEN: Argument = integer(option(LIMITS[1], None));
const BYTES_SCANNED: Argument = integer(option(LIMITS[2], None));
/// The retries that follow a run (MG-REQ-0736.2).
const RETRIES: Argument = integer(option(RETRIES_LEFT, None));

/// What `run` and `backfill` share with `plan`, then the limits and the key (MG-REQ-0710.1),
/// then the retries that follow it (MG-REQ-0736.2), then what only `run` takes: forcing the
/// schema gate (MG-REQ-0233.1), going on without a table (MG-REQ-0755.1) and accepting a change that breaks
/// who reads a table (MG-REQ-0668).
const RUN: [Argument; 18] = [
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
    Argument {
        repeatable: true,
        ..option(WITHOUT, None)
    },
    Argument {
        repeatable: true,
        ..option(ACCEPT, None)
    },
    option(REASON, None),
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const BACKFILL: [Argument; 15] = [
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
    GLOBAL[3],
];

/// The environment promoted, the one it is promoted to, `--dry-run`, which changes
/// nothing (MG-REQ-1222), and `--yes`, which does not ask (MG-REQ-1307.5).
const PROMOTE: [Argument; 10] = [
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
    GLOBAL[3],
];

/// The environment rolled back, `--dry-run`, which changes nothing (MG-REQ-1226.5,
/// MG-REQ-1226.6), and `--yes`, which does not ask (MG-REQ-1307.5).
const ROLLBACK: [Argument; 9] = [
    positional(SOURCE_ENV, true),
    flag(DRY_RUN),
    flag(YES),
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The run whose status is shown, whether to wait for its end and for how long, and the
/// environment, which is validated and filters nothing (MG-REQ-1316.1, MG-REQ-1316.2).
const RUN_STATUS: [Argument; 9] = [
    positional(RUN_ID, true),
    flag(WAIT),
    option(TIMEOUT, Some("10m")),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const INIT: [Argument; 13] = [
    option("--name", None),
    option(CATALOG_SECRET, None),
    option(DATA_PLACE, Some("warehouse/data")),
    option(FILES_PLACE, Some("files")),
    Argument {
        values: &BOOLEANS,
        ..option(ENCRYPTED, None)
    },
    flag(DEMO),
    flag(YES),
    flag(DRY_RUN),
    KEY,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const NEW_MODEL: [Argument; 11] = [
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
    GLOBAL[3],
];

const VALIDATE: [Argument; 6] = [
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// `python status`, `python install` and `python remove` (MG-REQ-0683).
const PYTHON: [Argument; 6] = [
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The environment scheduled, `prod` by default (MG-REQ-0748.1): `schedule` and
/// `schedule status`.
const SCHEDULE: [Argument; 6] = [
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// `schedule pause` and `schedule resume` change the state, once per key (MG-REQ-0750.2).
const SCHEDULE_CHANGE: [Argument; 7] = [
    ENVIRONMENT,
    KEY,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The model `why` explains, and its environment (MG-REQ-0740).
const WHY: [Argument; 7] = [
    positional(MODEL, true),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The environment `dev` works on (MG-REQ-1308.1).
const DEV: [Argument; 6] = [
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The environment whose current manifest `status` reads (MG-REQ-1121.1).
const STATUS: [Argument; 6] = [
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The model or column whose lineage is walked, exactly one direction, and the environment
/// whose current manifest is read (MG-REQ-1122.1).
const LINEAGE: [Argument; 9] = [
    positional(TARGET, true),
    flag(UPSTREAM),
    flag(DOWNSTREAM),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The server, or with `--manifest` the pieces of the interface (MG-REQ-1430, MG-REQ-1440).
const UI: [Argument; 10] = [
    integer(option(PORT, None)),
    flag(NO_OPEN),
    flag(MANIFEST),
    option(BASE, None),
    ENVIRONMENT,
    PROJECT,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

/// The value is read from standard input, never taken as an argument (MG-REQ-1007).
const SECRET_SET: [Argument; 7] = [
    positional("name", true),
    flag(DRY_RUN),
    KEY,
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
];

const SCHEMA: [Argument; 6] = [
    Argument {
        values: &NAMES,
        ..positional("command", false)
    },
    flag("--all"),
    GLOBAL[0],
    GLOBAL[1],
    GLOBAL[2],
    GLOBAL[3],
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
    pub fn summary(self) -> Text {
        Text::new(match self {
            Self::AddSource => "command-summary-add-source",
            Self::Audit => "command-summary-audit",
            Self::AuditVerify => "command-summary-audit-verify",
            Self::Backfill => "command-summary-backfill",
            Self::BackupVerify => "command-summary-backup-verify",
            Self::CatalogMove => "command-summary-catalog-move",
            Self::CatalogOpen => "command-summary-catalog-open",
            Self::Declare => "command-summary-declare",
            Self::Dev => "command-summary-dev",
            Self::Diff => "command-summary-diff",
            Self::Doctor => "command-summary-doctor",
            Self::Explain => "command-summary-explain",
            Self::Fmt => "command-summary-fmt",
            Self::Init => "command-summary-init",
            Self::Lineage => "command-summary-lineage",
            Self::Load => "command-summary-load",
            Self::Ls => "command-summary-ls",
            Self::Mv => "command-summary-mv",
            Self::NewModel => "command-summary-new-model",
            Self::Plan => "command-summary-plan",
            Self::Preview => "command-summary-preview",
            Self::Promote => "command-summary-promote",
            Self::PythonInstall => "command-summary-python-install",
            Self::PythonRemove => "command-summary-python-remove",
            Self::PythonStatus => "command-summary-python-status",
            Self::Rollback => "command-summary-rollback",
            Self::Run => "command-summary-run",
            Self::RunStatus => "command-summary-run-status",
            Self::Schedule => "command-summary-schedule",
            Self::SchedulePause => "command-summary-schedule-pause",
            Self::ScheduleResume => "command-summary-schedule-resume",
            Self::ScheduleStatus => "command-summary-schedule-status",
            Self::Schema => "command-summary-schema",
            Self::SecretSet => "command-summary-secret-set",
            Self::Status => "command-summary-status",
            Self::Test => "command-summary-test",
            Self::Ui => "command-summary-ui",
            Self::Validate => "command-summary-validate",
            Self::Versions => "command-summary-versions",
            Self::Why => "command-summary-why",
        })
    }

    // size: one sentence per argument, in one table
    /// What the argument `name` of the command is for, in one sentence; empty for a name it
    /// does not accept (MG-REQ-1356).
    pub fn purpose(self, name: &str) -> Text {
        let [wall_time, rows, bytes] = LIMITS;
        Text::new(match (self, name) {
            _ if name == wall_time => "command-purpose-max-wall-time",
            _ if name == rows => "command-purpose-max-rows-written",
            _ if name == bytes => "command-purpose-max-bytes-scanned",
            (Self::Promote, TARGET_ENV) => "command-purpose-target-env",
            (Self::CatalogMove, TO) => "command-purpose-catalog-to",
            (Self::AddSource, "name") => "command-purpose-add-source-name",
            (Self::Preview, AT) => "command-purpose-version-at",
            (Self::Versions, LIMIT) => "command-purpose-versions-limit",
            (Self::Versions, TABLE) => "command-purpose-versions-table",
            (_, LOADED) => "command-purpose-loaded",
            (_, WITHOUT) => "command-purpose-without",
            (_, ACCEPT) => "command-purpose-accept",
            (_, DECLARED) => "command-purpose-declared",
            (Self::Mv, TABLE) => "command-purpose-mv-table",
            (_, NEW_NAME) => "command-purpose-new-name",
            (Self::NewModel, "name") => "command-purpose-new-model-name",
            (Self::SecretSet, "name") => "command-purpose-secret-set-name",
            (Self::Promote, SOURCE_ENV) => "command-purpose-promote-source-env",
            (Self::Rollback, SOURCE_ENV) => "command-purpose-rollback-source-env",
            (Self::Preview, LIMIT) => "command-purpose-preview-limit",
            (Self::Ui, ENV) => "command-purpose-ui-env",
            (Self::Ui, JSON) => "command-purpose-ui-json",
            (_, PORT) => "command-purpose-port",
            (_, NO_OPEN) => "command-purpose-no-open",
            (Self::Ui, LANG) => "command-purpose-ui-lang",
            (_, LANG) => "command-purpose-lang",
            (_, MANIFEST) => "command-purpose-manifest",
            (_, BASE) => "command-purpose-base",
            (_, "--all") => "command-purpose-all",
            (_, "--gold") => "command-purpose-gold",
            (_, DATA_PLACE) => "command-purpose-data",
            (_, "--name") => "command-purpose-name",
            (_, CATALOG_SECRET) => "command-purpose-catalog-secret",
            (_, FILES_PLACE) => "command-purpose-files",
            (_, ENCRYPTED) => "command-purpose-encrypted",
            (_, "--py") => "command-purpose-py",
            (_, "--sql") => "command-purpose-sql",
            (_, "argument") => "command-purpose-argument",
            (_, "command") => "command-purpose-command",
            (_, CHECK) => "command-purpose-check",
            (_, DIRECTORY) => "command-purpose-directory",
            (_, DRY_RUN) => "command-purpose-dry-run",
            (_, ENV) => "command-purpose-env",
            (_, EXCLUDE) => "command-purpose-exclude",
            (_, FORCE_SCHEMA) => "command-purpose-force-schema",
            (_, FROM) => "command-purpose-from",
            (_, FROM_ENV) => "command-purpose-from-env",
            (_, IDEMPOTENCY_KEY) => "command-purpose-idempotency-key",
            (_, JSON) => "command-purpose-json",
            (_, MAX_PARALLEL) => "command-purpose-max-parallel",
            (_, MODEL) => "command-purpose-model",
            (_, OFFSET) => "command-purpose-offset",
            (_, PROJECT_FOLDER) => "command-purpose-project",
            (_, QUIET) => "command-purpose-quiet",
            (_, REASON) => "command-purpose-reason",
            (_, RETRIES_LEFT) => "command-purpose-retries-left",
            (_, RUN_ID) => "command-purpose-run-id",
            (_, SELECTION) => "command-purpose-selection",
            (_, SOURCE) => "command-purpose-source",
            (_, STEP) => "command-purpose-step",
            (_, TIMEOUT) => "command-purpose-timeout",
            (_, TO) => "command-purpose-to",
            (_, TO_ENV) => "command-purpose-to-env",
            (_, VERBOSE) => "command-purpose-verbose",
            (_, WAIT) => "command-purpose-wait",
            (_, YES) => "command-purpose-yes",
            (_, AT) => "command-purpose-at",
            (_, TABLE) => "command-purpose-table",
            (_, DEMO) => "command-purpose-demo",
            (_, DOWNSTREAM) => "command-purpose-downstream",
            (_, TARGET) => "command-purpose-target",
            (_, UPSTREAM) => "command-purpose-upstream",
            _ => return Text::verbatim(""),
        })
    }

    /// Every argument the command accepts, positional arguments first.
    pub fn arguments(self) -> &'static [Argument] {
        match self {
            Self::AddSource => &ADD_SOURCE,
            Self::Audit => &AUDIT,
            Self::AuditVerify => &AUDIT_VERIFY,
            Self::Backfill => &BACKFILL,
            Self::Declare => &DECLARE,
            Self::Dev => &DEV,
            Self::Diff => &DIFF,
            Self::Doctor => &DOCTOR,
            Self::Explain => &EXPLAIN,
            Self::Fmt => &FMT,
            Self::Init => &INIT,
            Self::Lineage => &LINEAGE,
            Self::Load => &LOAD,
            Self::Ls => &LS,
            Self::BackupVerify => &BACKUP_VERIFY,
            Self::CatalogMove => &CATALOG_MOVE,
            Self::CatalogOpen => &CATALOG_OPEN,
            Self::Mv => &MV,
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
            Self::Test => &TEST,
            Self::Ui => &UI,
            Self::Validate => &VALIDATE,
            Self::Versions => &VERSIONS,
            Self::Why => &WHY,
        }
    }

    /// The exit codes the command may end with.
    pub fn exit_codes(self) -> &'static [u8] {
        match self {
            Self::Run | Self::Backfill | Self::Load => &RUN_EXIT_CODES,
            Self::AuditVerify | Self::BackupVerify => &AUDIT_EXIT_CODES,
            Self::Promote => &PROMOTE_EXIT_CODES,
            Self::Rollback => &ROLLBACK_EXIT_CODES,
            Self::RunStatus => &RUN_STATUS_EXIT_CODES,
            Self::Schedule => &SCHEDULE_EXIT_CODES,
            Self::Test => &TEST_EXIT_CODES,
            _ => &EXIT_CODES,
        }
    }

    /// Whether `--json` makes the command print events; `schema` prints its document alone
    /// (MG-REQ-0261.1).
    pub fn json(self) -> bool {
        self != Self::Schema
    }

    /// Whether the command writes a journal and is in `runs`: `run`, `backfill`
    /// (MG-REQ-1102.1), `load` (MG-REQ-0756.2), `promote` (MG-REQ-1222.4) and `rollback` (MG-REQ-1226.6).
    pub fn journals(self) -> bool {
        matches!(
            self,
            Self::Run | Self::Backfill | Self::Load | Self::Promote | Self::Rollback
        )
    }

    /// Whether the command loads raw: `run`, `backfill` and `load`.
    pub fn loads(self) -> bool {
        matches!(self, Self::Run | Self::Backfill | Self::Load)
    }

    /// Whether the command reads and parses each file of the project once: `validate`, `ls` and
    /// `plan` (MG-REQ-1355.1). The scheduler does so at each of its turns.
    pub fn reads_project_once(self) -> bool {
        matches!(self, Self::Validate | Self::Ls | Self::Plan)
    }

    /// Whether the command opens operations or a catalog store, so that the state version is checked before it runs (MG-REQ-1541.2); `schema`,
    /// `validate`, `explain` and the commands that only read or write project
    /// files do not check it.
    pub fn needs_state(self) -> bool {
        matches!(
            self,
            Self::Audit
                | Self::AuditVerify
                | Self::Backfill
                | Self::CatalogMove
                | Self::CatalogOpen
                | Self::Declare
                | Self::Dev
                | Self::Diff
                | Self::Lineage
                | Self::Load
                | Self::Mv
                | Self::Plan
                | Self::Preview
                | Self::Promote
                | Self::Rollback
                | Self::Run
                | Self::RunStatus
                | Self::Status
                | Self::Ui
                | Self::Versions
                | Self::Why
        ) || self.schedules()
    }

    /// Whether the command may publish, which marks the published documents
    /// with the state version when there are none yet (MG-REQ-1541.1).
    pub fn writes_catalog(self) -> bool {
        matches!(
            self,
            Self::Backfill
                | Self::Dev
                | Self::Load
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
