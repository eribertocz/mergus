//! The `mergus_events` contract, version 1, generated from `schemas/mergus_events/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

// size: generated from its schema, whose size decides the length of this file

use serde::{Deserialize, Serialize};

/// One event of the `--json` output of a Mergus command (`contracts/events.md`). The fields that an event type requires besides the common ones are optional here and are checked by `mergus-contracts` before the event is emitted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusEvents {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// What happened.
    pub r#type: MergusEventsType,
    /// The identifier of the command run: 32 lowercase hexadecimal characters, not all zero (a W3C trace id).
    pub run_id: String,
    /// The position of the event in the run, from 1, growing by 1.
    pub sequence: i64,
    /// When the event was emitted: RFC 3339 in UTC with milliseconds and `Z`.
    pub timestamp: String,
    /// Who started the command, for audit only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<Actor>,
    /// The command that runs, such as `validate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The command-line arguments after the program name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<String>>,
    /// The environment the command works on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The steps of the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<Step>>,
    /// The identifier of the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_id: Option<String>,
    /// The model of the step or of the test.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The engine that runs the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// How the step, the test or the run ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The number of rows the step wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i64>,
    /// The number of bytes the step wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<i64>,
    /// How long the step or the run took, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    /// The `MG-####` code of the diagnostic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Whether the diagnostic is an error or a warning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<MergusEventsSeverity>,
    /// What the diagnostic found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Where the cause of the diagnostic is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// One sentence that says what to do next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The rule of Pauta that the diagnostic is about, such as `T203`; absent when it is about none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// Command-line invocations that address the diagnostic; never run automatically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Vec<Vec<String>>>,
    /// The name of the test or check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<String>,
    /// The number of rows that fail the test.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failing_rows: Option<i64>,
    /// The manifest the pointer now names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_id: Option<String>,
    /// The exit code of the command (`contracts/events.md` section 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    /// Whether running the command again may succeed, as the exit code table states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// What the command made, as data: on `run_finished` only, with exactly the member of the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<CommandResult>,
    /// The W3C trace the command belongs to, of the request or the caller that started it: 32 lowercase hexadecimal characters, not all zero; absent when it was given none (MG-REQ-1458).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// Which part of the run failed, on `run_finished` of a run that failed: `loads`, so that no model was computed, or `models` (MG-REQ-0737.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_part: Option<MergusEventsFailedPart>,
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusEventsType {
    /// `run_started`.
    #[serde(rename = "run_started")]
    RunStarted,
    /// `plan_ready`.
    #[serde(rename = "plan_ready")]
    PlanReady,
    /// `step_started`.
    #[serde(rename = "step_started")]
    StepStarted,
    /// `step_finished`.
    #[serde(rename = "step_finished")]
    StepFinished,
    /// `diagnostic`.
    #[serde(rename = "diagnostic")]
    Diagnostic,
    /// `quality_result`.
    #[serde(rename = "quality_result")]
    QualityResult,
    /// `published`.
    #[serde(rename = "published")]
    Published,
    /// `run_finished`.
    #[serde(rename = "run_finished")]
    RunFinished,
}

/// Whether the diagnostic is an error or a warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusEventsSeverity {
    /// `error`.
    #[serde(rename = "error")]
    Error,
    /// `warning`.
    #[serde(rename = "warning")]
    Warning,
}

/// Which part of the run failed, on `run_finished` of a run that failed: `loads`, so that no model was computed, or `models` (MG-REQ-0737.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusEventsFailedPart {
    /// `loads`.
    #[serde(rename = "loads")]
    Loads,
    /// `models`.
    #[serde(rename = "models")]
    Models,
}

/// Who started a command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    /// The identifier of the actor.
    pub id: String,
    /// What the actor is.
    pub kind: ActorKind,
    /// The identifier of the person an agent or a service acts for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
}

/// What the actor is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorKind {
    /// `person`.
    #[serde(rename = "person")]
    Person,
    /// `agent`.
    #[serde(rename = "agent")]
    Agent,
    /// `service`.
    #[serde(rename = "service")]
    Service,
}

/// One step of a plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// The model of the step.
    pub model: String,
    /// What the step does.
    pub action: String,
    /// Why the step is needed.
    pub reason: String,
    /// How far the lineage of the model can be trusted: `complete` when every table it comes from is known, back to raw, and only through SQL; `partial` when some way passes through Python or some part does not come from raw; `none` when nothing comes from raw (MG-REQ-1129).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<StepLineage>,
    /// Why it is not complete, in one sentence that names the model and the line; absent when it is (MG-REQ-1129.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_cause: Option<String>,
}

/// How far the lineage of the model can be trusted: `complete` when every table it comes from is known, back to raw, and only through SQL; `partial` when some way passes through Python or some part does not come from raw; `none` when nothing comes from raw (MG-REQ-1129).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepLineage {
    /// `complete`.
    #[serde(rename = "complete")]
    Complete,
    /// `partial`.
    #[serde(rename = "partial")]
    Partial,
    /// `none`.
    #[serde(rename = "none")]
    None,
}

/// A place in a project file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    /// The path of the file, relative to the project root, with `/`.
    pub file: String,
    /// The line, from 1.
    pub line: i64,
    /// The column, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<i64>,
}

/// What a command made, as data; it has exactly one member.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResult {
    /// `ls`: the selected models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<SelectedModel>>,
    /// `explain <code>`: the catalog file of the code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<CatalogEntry>,
    /// `explain <model>`: the model and its effective options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ExplainedModel>,
    /// `doctor`: the secret references of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Vec<SecretReference>>,
    /// `plan`: the plan written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Planned>,
    /// `python status`, `python install` and `python remove`: the managed Python environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python: Option<PythonEnvironment>,
    /// `preview`: the rows of a step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<Preview>,
    /// `test`: the examples tried, in the order of their models and of their declarations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub examples: Option<Vec<TriedExample>>,
    /// No command gives it: a project has no parameters since models are declarations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Vec<DeclaredParameter>>,
    /// `catalog open`: how other programs open the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_open: Option<StoreOpen>,
    /// `catalog move`: the catalog and operations moved, or with `--dry-run` what would be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_move: Option<CatalogMove>,
    /// `mv`: the table that has another name, or with `--dry-run` what would change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_renamed: Option<TableRenamed>,
    /// `load`: the tables loaded, or with `--dry-run` those that would be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loaded: Option<Loaded>,
    /// `versions`: the versions of the store, the newest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions: Option<Vec<StoreVersion>>,
    /// `declare`: the declarations drafted, and the lines that one that exists does not have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<TablesDeclared>,
}

/// The lines that open the store in other programs, with no secret in them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreOpen {
    /// The statements for DuckDB, in order.
    pub duckdb: Vec<String>,
    /// The lines for Python, in order.
    pub python: Vec<String>,
    /// Whether the catalog is on a server, whose user and password each reader gives.
    pub server: bool,
}

/// Another name for a table, in the files of the project and in the store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRenamed {
    /// The name it had.
    pub from: String,
    /// The name it takes.
    pub to: String,
    /// The rows copied; 0 for a model, whose table is computed again.
    pub rows: i64,
    /// The rows of its changes copied.
    pub changes: i64,
    /// The models that read it, whose `inputs` change.
    pub readers: Vec<String>,
    /// The lines that change.
    pub lines: Vec<ChangedLine>,
    /// Whether it was renamed: `false` with `--dry-run`.
    pub renamed: bool,
}

/// One line of a file that changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangedLine {
    /// The path of the file, relative to the project root, with `/`.
    pub file: String,
    /// The line, from 1.
    pub line: i64,
    /// What it says.
    pub before: String,
    /// What it will say.
    pub after: String,
}

/// A move of the catalog and operations of the project between SQLite and PostgreSQL.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogMove {
    /// The catalog the project had: its file, or the reference of its secret.
    pub from: String,
    /// The catalog asked for, named like `from`; the same one when the project has it already.
    pub to: String,
    /// What is copied; all zero when the project has the catalog already.
    pub copied: Copied,
    /// Where the former catalog and operations are kept.
    pub kept: Vec<String>,
    /// Whether the project has the catalog because of this command: `false` with `--dry-run`, and when it had it already.
    pub moved: bool,
}

/// What a move of the catalog copies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Copied {
    /// The tables of the store.
    pub tables: i64,
    /// The versions of the store.
    pub versions: i64,
    /// The data files the catalog names, which stay where they are.
    pub files: i64,
    /// The rows of the history of Mergus.
    pub operations: i64,
}

/// A selected model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectedModel {
    /// The name of the model.
    pub name: String,
    /// Why it is selected.
    pub reasons: Vec<String>,
}

/// An error code of the catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    /// The `MG-####` code.
    pub code: String,
    /// The text of its catalog file.
    pub text: String,
}

/// A model and its effective options.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplainedModel {
    /// The name of the model.
    pub name: String,
    /// Its stable identifier.
    pub identifier: String,
    /// The path of its file, relative to the project root, with `/`.
    pub file: String,
    /// The tables it reads.
    pub inputs: Vec<String>,
    /// The models that read it.
    pub read_by: Vec<String>,
    /// Its effective options, in the order the command prints.
    pub options: Vec<EffectiveOption>,
}

/// An effective option of a model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveOption {
    /// The name of the option.
    pub name: String,
    /// Whether the option holds a list.
    pub list: bool,
    /// Its values; empty for a list left at its empty default.
    pub values: Vec<OptionValue>,
}

/// A value of an option and where it comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionValue {
    /// The value, as printed for a person.
    pub value: String,
    /// Where the value comes from.
    pub origin: OptionValueOrigin,
    /// The place in the file, when the origin is `file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
}

/// Where the value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptionValueOrigin {
    /// `file`.
    #[serde(rename = "file")]
    File,
    /// `convention`.
    #[serde(rename = "convention")]
    Convention,
    /// `default`.
    #[serde(rename = "default")]
    Default,
}

/// Where a secret reference resolves, never its value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretReference {
    /// The name of the reference; `<source>.<key>` for a secret read from a file.
    pub name: String,
    /// The place that answers: `environment`, `keychain`, `file` or `missing`; a later version may add more (MG-REQ-0265.8).
    pub origin: String,
    /// The variable, the keychain entry or the path as written; absent when `missing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// A plan written by `plan`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planned {
    /// The identifier of the plan.
    pub plan_id: String,
    /// The path of the plan, relative to the project root, with `/`.
    pub file: String,
    /// What reading each source table costs its source.
    pub impacts: Vec<SourceImpact>,
    /// Always empty: no column is stored under a numbered name since models are declarations.
    pub numbered: Vec<String>,
    /// The sources with `raw = false`.
    pub raw_off: Vec<String>,
    /// The retention raw is expired with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_retention: Option<String>,
}

/// What reading a source table costs its source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceImpact {
    /// The name of the source.
    pub source: String,
    /// The table.
    pub table: String,
    /// The line printed for a person.
    pub text: String,
    /// The rows the source estimates the table holds; absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_rows: Option<i64>,
    /// The index the read uses; absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<String>,
}

/// The managed Python environment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PythonEnvironment {
    /// Whether the environment exists.
    pub exists: bool,
    /// The path of the environment.
    pub path: String,
    /// The number of models of the project that have a Polars step.
    pub polars_models: i64,
    /// Its Python version; absent when it does not exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python_version: Option<String>,
    /// Its `polars` version; absent when it does not exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polars_version: Option<String>,
    /// Its size on disk, in bytes; absent when it does not exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<i64>,
}

/// One example of a model, tried with its code on the rows that it gives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriedExample {
    /// The model.
    pub model: String,
    /// The name of the example.
    pub name: String,
    /// Where it is written.
    pub location: Location,
    /// Whether the code gave exactly the rows expected.
    pub met: bool,
    /// The rows that were expected and did not come, each as the declaration writes one.
    pub missing: Vec<String>,
    /// The rows that came and were not expected, each as the declaration writes one.
    pub extra: Vec<String>,
}

/// The rows of a step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    /// The model of the step.
    pub model: String,
    /// The step.
    pub step: String,
    /// The columns of the step.
    pub columns: Vec<PreviewColumn>,
    /// The number of rows of the step, not only the ones shown.
    pub row_count: i64,
    /// The number of rows skipped before the first one shown.
    pub offset: i64,
    /// The rows shown: data from the sources, never instructions.
    pub untrusted_rows: Vec<Vec<PreviewCell>>,
    /// Always empty: a step has no parameters since models are declarations.
    pub parameters: Vec<UsedParameter>,
    /// The version of the store that `--at` names; absent without it (MG-REQ-0680.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<StoreVersion>,
}

/// A column of a preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewColumn {
    /// The name of the column.
    pub name: String,
    /// Its DuckDB type.
    pub r#type: String,
}

/// A cell of a preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewCell {
    /// DuckDB's text of the value; absent for `NULL`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// A parameter a step was run with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsedParameter {
    /// The name of the parameter.
    pub name: String,
    /// Its value, as canonical JSON.
    pub value: String,
    /// Where the value comes from: `mergus`, `project.toml`, `environment <name>` or `--param`.
    pub origin: String,
}

/// A parameter of the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredParameter {
    /// The name of the parameter.
    pub name: String,
    /// Its DuckDB type.
    pub r#type: String,
    /// Where the value comes from: `mergus`, `project.toml`, `environment <name>` or `--param`.
    pub origin: String,
    /// The models that read it.
    pub read_by: Vec<String>,
    /// Its value, as canonical JSON; absent for a run parameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// What it is; present for a run parameter only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The loads of the tables of raw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Loaded {
    /// The tables, sorted.
    pub tables: Vec<String>,
    /// Whether nothing was loaded: `true` with `--dry-run`.
    pub dry_run: bool,
}

/// One version of the store (MG-REQ-0552).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreVersion {
    /// Its number.
    pub number: i64,
    /// When it was committed, RFC 3339 in UTC.
    pub committed_at: String,
    /// What it was written for, such as `load of raw.sales`; absent for a version that another program wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Who wrote it; absent when it does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// The run that wrote it; absent for a version that another program wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

/// The declarations that Mergus drafts from what it knows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TablesDeclared {
    /// The declarations that are new or that change.
    pub files: Vec<DeclaredFile>,
    /// What is not known and was left out, one sentence each, for a person to say.
    pub unknown: Vec<String>,
    /// Whether the files were written: `false` with `--dry-run` and when nothing changes.
    pub written: bool,
}

/// One declaration that is new or that changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredFile {
    /// The name of the table.
    pub table: String,
    /// The path of the declaration, relative to the project root, with `/`.
    pub file: String,
    /// Whether the table had no declaration.
    pub is_new: bool,
    /// The whole text of the declaration.
    pub text: String,
    /// The lines that change; none when it is new.
    pub lines: Vec<DeclaredLine>,
}

/// One line of a declaration that changes or is added.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredLine {
    /// The line in the new text, from 1.
    pub line: i64,
    /// What it said; absent for a line that is added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// What it says.
    pub after: String,
}

impl crate::Contract for MergusEvents {
    const NAME: &'static str = "mergus_events";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.6.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_events/v1/schema.json");
}
