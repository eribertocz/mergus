//! Read and validate the project: files, `project.toml`, folder `mergus.toml`.
//!
//! [`read_layout`] walks a project through the [`FileSystem`](mergus_ports::FileSystem) port
//! given by the caller and returns its [`Layout`]: one [`Model`] per `.sql` or `.py` file
//! under `models/`, named after the file stem (MG-REQ-0302), published as
//! `gold.<schema>.<table>` when it sits at `models/gold/<schema>/<table>` (MG-REQ-0304). File
//! contents are never read, so no comment or decorator has meaning (MG-REQ-0301). Every
//! failure is collected as a typed [`ProjectError`].
//!
//! [`read_configuration`] reads `project.toml` and every `sources/<source>.toml`, checks them
//! against the JSON Schemas of `schemas/` of this crate (MG-REQ-0316), rejects expressions
//! (MG-REQ-0364) and returns each file as JSON with its canonical form (MG-REQ-0318).
//! [`key_line`] gives the line of a key in such a file, so that other crates locate their
//! problems without parsing TOML themselves (MG-REQ-0186).
//! [`deprecated_values`] finds the durations, windows and delete columns in a deprecated form
//! (MG-REQ-0384.4), and [`check_lists`] the tests written as a list (MG-REQ-0806.6).
//! [`Configuration::for_environment`] gives the configuration an environment sees: `prod`, by
//! default, or one of `[environments.<name>]`, which overrides the gold zone (MG-REQ-1206) and
//! the values of the [`Parameters`] that `[parameters]` declares (MG-REQ-0693).
//!
//! [`read_renames`] reads `ids.toml` (MG-REQ-0370), and [`Identifiers`] gives each model,
//! source, source table and column its stable identifier (MG-REQ-0209): the stored one, or one
//! derived from its name (MG-REQ-0369), never shared (MG-REQ-0371).
//!
//! [`check_sql_models`] checks each `.sql` model on the tree DuckDB's parser gives through the
//! [`SqlParser`](mergus_ports::SqlParser) port (MG-REQ-0193): it reads only models, declared
//! source tables and seeds (MG-REQ-0373) and is one read-only `SELECT` (MG-REQ-0374).
//! [`read_model_reads`] returns what each `.sql` and `.py` model names: its tables, with the
//! cycles of both languages found in one pass (MG-REQ-0375), its parameters (MG-REQ-0694,
//! MG-REQ-0695) and the functions it calls (MG-REQ-0644.1). [`parameter_name_problems`] finds
//! what is named like a parameter (MG-REQ-0693.3).
//!
//! [`read_sql_step`] reads one `.sql` model as a [`SqlStep`]: its text, unchanged, and its
//! parameters (MG-REQ-0603, MG-REQ-0694), bound by [`SqlStep::bind`], never substituted.
//! [`sql_schema`] gives the columns of a step through the
//! [`Database`](mergus_ports::Database) port, with the project's macros and a typed value for
//! each parameter against empty input tables, so no data is read (MG-REQ-0604).
//!
//! [`read_sql_steps`] gives the steps of a `.sql` model, its top-level common table expressions
//! and its final query (MG-REQ-0671), and [`read_python_steps`] those of a `.py` model;
//! [`canonical_sql`] writes them in their one form (MG-REQ-0677), and [`edit_sql_steps`] does
//! one [`StepEdit`] on them, with the references between them rewritten (MG-REQ-0377).
//!
//! [`PartitionBy`] reads `partition_by`, `date_trunc('<grain>', <column>)` or its deprecated
//! form, which [`deprecated_partitions`] finds (MG-REQ-0658).
//!
//! [`read_macros`] runs each `macros/*.sql` through the
//! [`Database`](mergus_ports::Database) port in a sandboxed session, which must show only new
//! macros (MG-REQ-0641), with unique names that shadow no built-in (MG-REQ-0642); and
//! [`Macros::fingerprint_inputs`] gives the macros a model uses, directly or through another
//! macro, as fingerprint inputs (MG-REQ-0644). [`read_seeds`] checks each `seeds/<name>.csv`
//! against its `[seeds.<name>]`, hashes it for the fingerprints of its readers (MG-REQ-0645)
//! and warns about a large one (MG-REQ-0646).
//!
//! [`read_python_model`] reads one `.py` model through the [`Python`](mergus_ports::Python)
//! port, which parses it without importing it (MG-REQ-0611): its public top-level functions
//! are its [`PythonStep`]s (MG-REQ-0612), each returns a Polars LazyFrame
//! (MG-REQ-0687), each parameter is an [`InputSource`] (MG-REQ-0614); the step named like the file
//! is the result (MG-REQ-0615), and no call makes data eager (MG-REQ-0616).
//! [`read_python_lib`] reads `lib/*.py` the same way, and [`PythonLib::fingerprint_inputs`]
//! gives the `lib` modules a model imports, directly or through each other (MG-REQ-0618);
//! nothing else but `polars` and the standard library is imported (MG-REQ-0687.2).
//!
//! A [`ReadProject`] is the whole project once stage 1 of a run read it: the layout, the
//! configuration, the macros, the seeds and each [`ReadModel`] (MG-REQ-0701).

#![forbid(unsafe_code)]

mod config;
mod error;
mod ids;
mod layout;
mod names;
mod objects;
mod python;
mod read;
mod reuse;
mod sql;

pub use config::{
    CheckList, ConfigFile, ConfigKind, Configuration, Cron, DEFAULT_EVERY, DEFAULT_PAUSE_AFTER,
    DEFAULT_PROMOTION_BRANCH, DEFAULT_TIME_ZONE, DeprecatedValue, Effective, ModelOptions, Origin,
    PROD, Parameter, ParameterOrigin, ParameterType, ParameterValueError, Parameters,
    ProjectLimits, RUN_PARAMETERS, RunParameter, ScalarType, Schedule, SecretForm, SecretUse,
    Section, Setting, Source, Trigger, TriggerKind, UndeclaredEnvironment, check_lists,
    deprecated_values, is_dev, key_line, parse_positive, parse_wall_time, read_configuration,
    read_model_options, secret_references, secrets_of, toml_to_json,
};
pub use error::{
    LayoutError, NameKind, ParameterError, ProjectError, ProjectWarning, PythonModelError,
    StepEditError, StepEditRefusal, StepError,
};
pub use ids::{IdKind, Identifier, Identifiers, Renames, derive_identifier, read_renames};
pub use layout::{Layout, Model, ModelLanguage, Publication, read_layout};
pub use names::{closest_name, is_valid_name, suggest_valid_name};
pub use objects::parameter_name_problems;
pub use python::{
    InputSource, PythonLib, PythonLibModule, PythonModel, PythonStep, StepInput, read_python_lib,
    read_python_model, read_python_steps,
};
pub use read::{ReadModel, ReadProject};
pub use reuse::{LARGE_SEED_BYTES, Macro, Macros, Seed, Seeds, read_macros, read_seeds, sql_calls};
pub use sql::{
    DeprecatedPartition, KnownTables, ModelReads, PARTITION_BY, PartitionBy, RunParameters,
    SchemaSession, SqlStep, StepEdit, StepHeader, StepPlace, WrittenStep, canonical_sql, check_sql,
    check_sql_models, deprecated_partitions, edit_sql_steps, read_model_reads, read_sql_step,
    read_sql_steps, sql_schema,
};
