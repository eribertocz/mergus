//! Read and validate the project: files, `project.toml`, folder `mergus.toml`.
//!
//! [`read_declarations`] reads the `<table>.model.yaml` files, written in Pauta, and gives every
//! rule of Pauta they break as a [`Fault`] (MG-REQ-0600). [`read_layout`] walks a project through
//! the [`FileSystem`](mergus_ports::FileSystem) port given by the caller and returns its
//! [`Layout`]: one [`Model`] per declaration with code, named as it says (MG-REQ-0387) and
//! published when its schema is `gold` (MG-REQ-0389). Every failure is collected as a typed
//! [`ProjectError`].
//!
//! [`read_query`] reads the SQL of a model on the tree DuckDB's parser gives through the
//! [`SqlParser`](mergus_ports::SqlParser) port (MG-REQ-0193): it is one query of its inputs, each
//! by its local name, and of functions that read nothing (MG-REQ-0388, MG-REQ-0606).
//! [`check_result`] compares what the code gives with the declared columns, and
//! [`declared_result`] is the query of those columns over the text of the person, which stays as
//! it is written (MG-REQ-0604, MG-REQ-0630).
//!
//! [`read_configuration`] reads `project.toml` and every `code/sources/<source>.toml`, checks them
//! against the JSON Schemas of `schemas/` of this crate (MG-REQ-0316), rejects expressions
//! (MG-REQ-0364) and returns each file as JSON with its canonical form (MG-REQ-0318).
//! [`Configuration::loaded_tables`] gives the tables of `raw` that the connections load
//! (MG-REQ-0387.2).
//! [`key_line`] gives the line of a key in such a file, so that other crates locate their
//! problems without parsing TOML themselves (MG-REQ-0186).
//! [`Configuration::for_environment`] gives the configuration an environment sees: `prod`, by
//! default, or one of `[environments.<name>]`, which overrides the store (MG-REQ-1206).
//!
//! [`read_renames`] reads `ids.toml` (MG-REQ-0370), and [`Identifiers`] gives each model,
//! source, source table and column its stable identifier (MG-REQ-0209): the stored one, or one
//! derived from its name (MG-REQ-0369), never shared (MG-REQ-0371).
//!
//! [`read_sql_steps`] gives the top-level common table expressions of a `.sql` model and its final
//! query (MG-REQ-0671), and [`canonical_sql`] writes them in their one form (MG-REQ-0677).
//!
//! [`PartitionBy`] reads `partition_by`, `date_trunc('<grain>', <column>)` (MG-REQ-0658).
//!
//! [`read_seeds`] checks each `code/seeds/<name>.csv` against its `[seeds.<name>]`, hashes it for
//! the fingerprints of its readers (MG-REQ-0645) and warns about a large one (MG-REQ-0646).
//!
//! [`read_python_model`] reads one `.py` model through the [`Python`](mergus_ports::Python)
//! port, which parses it without importing it (MG-REQ-0611): its public top-level functions
//! are its [`PythonStep`]s (MG-REQ-0612), each returns a Polars LazyFrame
//! (MG-REQ-0687), each parameter is an [`InputSource`] (MG-REQ-0614); one of them
//! is the result (MG-REQ-0615), and no call makes data eager (MG-REQ-0616).
//! [`read_python_lib`] reads `code/lib/*.py` the same way, and [`PythonLib::fingerprint_inputs`]
//! gives the `lib` modules a model imports, directly or through each other (MG-REQ-0618);
//! nothing else but `polars` and the standard library is imported (MG-REQ-0687.2).
//!
//! A [`ReadProject`] is the whole project once stage 1 of a run read it: the layout, the
//! configuration, the seeds and each [`ReadModel`] (MG-REQ-0701).

#![forbid(unsafe_code)]

mod config;
mod error;
mod ids;
mod kept;
mod layout;
mod metrics;
mod names;
mod pauta;
mod python;
mod read;
mod reuse;
mod sql;
mod tables;
mod toml_string;
mod trust;

pub use config::{
    CODE, Catalog, ConfigFile, ConfigKind, Configuration, Cron, DEFAULT_EVERY, DEFAULT_PAUSE_AFTER,
    DEFAULT_PROMOTION_BRANCH, DEFAULT_TIME_ZONE, Effective, Loadable, MERGUS, ModelOptions, Origin,
    PROD, ProjectLimits, Schedule, SecretForm, SecretUse, Setting, Source, Trigger, TriggerKind,
    TriggerLoad, UndeclaredEnvironment, VersionName, Warehouse, catalog_of, dev_folder, is_dev,
    is_when_or_how, key_line, parent, parse_positive, parse_wall_time, plain, read_configuration,
    read_loadable, read_model_options, secret_references, secrets_of, toml_to_json, work_folder,
};
pub use error::{LayoutError, NameKind, ProjectError, ProjectWarning, PythonModelError};
pub use ids::{IdKind, Identifier, Identifiers, Renames, derive_identifier, read_renames};
pub use kept::{Kept, layer_warnings, unread_gold};
pub use layout::{Layout, Model, ModelLanguage, RAW, is_reserved, read_layout};
pub use metrics::metrics_of;
pub use names::{
    called, closest_name, closest_table, is_table_name, is_valid_name, suggest_table_name,
    suggest_valid_name,
};
pub use pauta::{
    Breaking, Check, Code, CodeFile, Column, DUCKDB, DataType, Declaration, Difference, Example,
    Fault, History, Input, Literal, PAUTA_COMMIT, PAUTA_VERSION, Parts, Query, RESULT, Row, Rule,
    Shape, accepted_columns, breaking_detail, check_result, code_alone, comparable,
    declared_result, describe_query, describe_reading, difference, new_model_files, nfc,
    prepare_checks, prepare_queries, read_declaration, read_declarations, read_names, read_query,
    row_query, yaml,
};
pub use python::{
    InputSource, PythonLib, PythonLibModule, PythonModel, PythonStep, StepInput, read_python_lib,
    read_python_model,
};
pub use read::{ReadModel, ReadProject};
pub use reuse::{LARGE_SEED_BYTES, Seed, Seeds, read_seeds};
pub use sql::{
    PARTITION_BY, PartitionBy, SqlSteps, StepHeader, WithNames, WrittenStep, canonical_sql,
    is_one_with, model_sql, read_sql_steps,
};
pub use tables::{CHANGES, LoadedTable};
pub use toml_string::toml_string;
pub use trust::Trust;
