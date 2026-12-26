//! Extract from databases (ADBC) and files.
//!
//! In this phase the crate holds the checks of the source files that `mergus-project` has
//! read and validated against their schema (MG-REQ-0376). [`check_sources`] returns every
//! [`SourceProblem`] of a [`Configuration`](mergus_project::Configuration):
//!
//! - a `connect` or `live` source whose `engine` is missing or not in the allowlist of its
//!   mode, a `database` source without `postgresql` or `duckdb` in `copy` mode, and another
//!   `copy` source that declares an `engine` (MG-REQ-0409);
//! - an incremental table without `key` (MG-REQ-0414);
//! - an incremental table without `deletes`, a warning (MG-REQ-0416).
//!
//! [`SourceKind`] and [`Mode`] are the kinds (MG-REQ-0401) and modes of a source.
//!
//! [`attach_duckdb_file`] and [`attach_postgres`] attach a database source read-only through
//! the `Database` port (MG-REQ-0421, MG-REQ-0196) and identify the engine that answers before
//! any data is read (MG-REQ-0410).
//!
//! [`declared_tables`] lists the tables a source declares, the only ones extracted
//! (MG-REQ-0402), and [`DeclaredTable::raw`] names the raw tables each lands in
//! (MG-REQ-0403). [`read_table`] reads one table in chunks, with the caller's projection and
//! incremental mark pushed down (MG-REQ-0404), completely when it has no `incremental`
//! (MG-REQ-0411), and by keyset pagination when chunks are asked (MG-REQ-0417);
//! [`extract_source`] reads every declared table of a source.
//!
//! [`copied_tables`] are the tables extracted into raw: none of a `connect` or `live` source,
//! whose extraction reads nothing (MG-REQ-0405). [`source_columns`] and [`breaking_changes`]
//! find a dropped or renamed column or a type change since the last load, a [`SchemaChange`]
//! that stops the table (MG-REQ-0407). [`extract_source_timed`] reads a source with both, and
//! records the start and the end of each table's read and their spread (MG-REQ-0419).
//!
//! [`IncrementalReader`] reads an incremental table from `watermark − overlap`
//! (MG-REQ-0412), chunk by chunk, and moves past a chunk only once the caller committed it
//! (MG-REQ-0413, MG-REQ-0418), and stops before the first chunk when rows of a keyed table
//! have a NULL in a key column (MG-REQ-0417.1); [`IncrementalReader::watermark`] is the watermark of committed rows. [`IncrementalReader::project`]
//! leaves out the columns a `[pii]` decision blocks and reads those it pseudonymizes as
//! `VARCHAR` (MG-REQ-1031, MG-REQ-1033.2). It detects
//! deletes as [`load_options`] declare them (MG-REQ-0415) and reports very late rows,
//! [`LateRows`] (MG-REQ-0420).
//!
//! [`SourceCare`] holds the care options of a source (`extract/source-care.md`): every
//! extraction query goes through the `replica` when it is set
//! ([`SourceCare::extraction_reference`], MG-REQ-0426), and `load` and `max_connections` set
//! the [`Budget`] of [`Load::table`] (MG-REQ-0427). [`read_with_brake`] reads a table at the
//! pace of a [`Brake`] and stops after three consecutive failures with a [`SourceIncident`]
//! (MG-REQ-0428). [`wait_for_window`] holds a full load or a backfill until the [`Window`]
//! opens (MG-REQ-0430). [`check_indexes`] returns an [`IndexWarning`] for each key or
//! incremental column without an index (MG-REQ-0431), and [`source_impact`] the
//! [`TableImpact`] `mergus plan` shows (MG-REQ-0432). A source that cannot be reached or read
//! is an [`InspectError`] for `doctor` and an [`ImpactUnknown`] warning for `plan`.
//!
//! [`list_files`] lists the files of a file table, the regular files under its location
//! that match its globs, in the order of their relative paths (MG-REQ-0452), with
//! [`hive_partitions`] for `hive_partitioning`. [`RawNames`] gives each column of a file its
//! raw name: the name the file or `rename` gives, kept as it is, numbered `<name>_<n>` when
//! taken ([`Renumbered`]), and held once given; a `rename` target equal to an existing raw
//! column but for letter case is a [`RenameCase`] (MG-REQ-0455).
//!
//! [`file_options`] reads the options of a file table. [`sniff_dialect`], [`file_columns`]
//! and [`read_file`] read one file with DuckDB, strictly, through a connection whose
//! external access is limited to the location (MG-REQ-0454); [`common_type`] and
//! [`lossless`] decide and hold the raw type of each column (MG-REQ-0456). [`form_stats`] and
//! [`formed_batch`] read the numbers and dates of a CSV file in the forms of `decimal` and `dates`.
//!
//! [`describe_workbook`] and [`read_workbook`] read an Excel file, cell by cell: its sheets, its
//! header, what each column holds and everything a person must be told (MG-REQ-0461 to
//! MG-REQ-0463).

#![forbid(unsafe_code)]

mod brake;
mod care;
mod check;
mod compare;
mod compare_keys;
mod copied;
mod engine;
mod excel;
mod file_forms;
mod file_layout;
mod file_names;
mod file_options;
mod file_read;
mod file_sql;
mod file_types;
mod folder;
mod glob;
mod impact;
mod incremental;
mod incremental_error;
mod index;
mod inspect;
mod kind;
mod listing;
mod marks;
mod names;
mod newer;
mod null_keys;
mod options;
mod pii_check;
mod problem;
mod read;
mod schema_change;
mod snapshot;
mod table;
mod temporal;
mod window;

pub use brake::{AfterFailure, Brake, SourceIncident, read_with_brake};
pub use care::{Budget, Load, SourceCare};
pub use check::{check_pii, check_sources};
pub use compare::{Comparison, Found};
pub use copied::copied_tables;
pub use engine::{
    AttachedSource, ConnectError, DatabaseEngine, EngineIdentity, attach_duckdb_file,
    attach_postgres,
};
pub use excel::{
    Area, CellRef, Cells, ColumnStats, ExcelError, ExcelField, ExcelFile, ExcelOptions, ExcelRead,
    ExcelScan, KnownNames, SOURCE_SHEET, TextForms, describe_workbook, read_workbook,
};
pub use file_forms::{FormedColumn, form_stats, formed_batch, in_forms};
pub use file_layout::{json_layout, refuse_encrypted};
pub use file_options::{CsvOptions, FileFormat, FileOptions, Vanished, file_options};
pub use file_read::{
    Dialect, FileColumn, FileReadError, FileScan, ReadColumn, file_columns, read_file,
    sniff_dialect,
};
pub use file_types::{common_type, lossless, sql_type, witness};
pub use folder::{
    ChangeRefused, FolderProposal, FoundTable, Presence, ProposedColumn, ProposedTable,
    propose_tables,
};
pub use impact::{PG_ESTIMATES, SCHEMA_ESTIMATES, TableImpact, source_impact};
pub use incremental::{Chunk, IncrementalReader, Start};
pub use incremental_error::{ExtractError, LateRows};
pub use index::{IndexWarning, PG_INDEXES, SCHEMA_INDEXES, Unindexed, check_indexes};
pub use inspect::{ImpactUnknown, InspectError};
pub use kind::{Mode, SourceKind};
pub use listing::{FileTable, ListedFile, Listing, ListingError, hive_partitions, list_files};
pub use names::{Assigned, RawColumn, RawNames, RenameCase, Renumbered};
pub use newer::has_newer;
pub use options::{DEFAULT_OVERLAP, DeleteCheck, DeletePolicy, LoadOptions, load_options};
pub use problem::{Severity, SourceProblem};
pub use read::{Projection, ReadOptions, TableExtraction, TableReader, extract_source, read_table};
pub use schema_change::{
    ColumnChange, SchemaChange, SourceColumn, breaking_changes, source_columns,
};
pub use snapshot::{SourceExtraction, TableRead, extract_source_timed};
pub use table::{DeclaredTable, RawTables, declared_tables};
pub use temporal::Temporal;
pub use window::{LoadKind, Window, wait_for_window};
