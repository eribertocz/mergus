//! Load extracted rows into raw: chunks, files, resume and PII at load.
//!
//! It writes raw (MG-REQ-0511, MG-REQ-0512, MG-REQ-0518, MG-REQ-0532):
//!
//! - [`store_of`] gives the store of a project, [`open_store`] opens it to write and
//!   [`read_store`] only to read;
//! - [`load_raw`] writes one [`RawLoad`] into `raw.<table>__changes` and
//!   `raw.<table>`, with the source's native types and the metadata columns, and its
//!   row of `mergus.loads`, in one commit (MG-REQ-0542.1).
//!
//! It keeps the retention of raw (MG-REQ-0513, MG-REQ-0516, MG-REQ-0517):
//!
//! - [`expire_raw`] expires raw, as maintenance only, with [`raw_retention`]: the longest
//!   retention of the sources that keep raw, 30 days by default.
//!
//! [`load_table`] reads a table by chunks, each kept as a part in the work folder until one
//! commit writes them all with its record, and goes on after the last part of a load that was
//! interrupted (MG-REQ-0469, MG-REQ-0412, MG-REQ-0413, MG-REQ-0415, MG-REQ-0420, MG-REQ-0143). It
//! applies the source's `[pii]` decisions to every chunk before it is kept (MG-REQ-1031), with
//! the key [`RawLoads::open`] resolves once, before any source is read (MG-REQ-1033.1).
//!
//! [`load_files`] loads a table of a `files` source: content decides what is read, each file
//! read is a part of one commit, the current table is defined by file, `mergus.load_files` records
//! every file considered, and `mergus.raw_columns` the name each new raw column holds
//! (MG-REQ-0453 to MG-REQ-0459).
//!
//! Both pass the columns raw does not have, with no `[pii]` decision, through the PII
//! detector: one that looks personal never reaches raw and is a [`HeldColumn`], an `MG-1008`
//! warning; one that passes is a [`PassedColumn`] line of the report (MG-REQ-0406).
//!
//! [`RawLoads`] loads the tables of raw before anything is planned, each one alone and in one
//! commit (MG-REQ-0753), and records the last complete raw (MG-REQ-0757). [`RunInputs`] gives the
//! models of a plan what they read of it, with the columns of each table (MG-REQ-0704,
//! MG-REQ-0645, MG-REQ-0517): the [`RawSnapshot`] and the [`BytesScanned`] of the plan.
//!
//! [`check_source`] tells a `source` trigger of the schedule whether the source has data raw
//! does not (MG-REQ-0733.4).

#![forbid(unsafe_code)]

mod chunk_bound;
mod chunk_finish;
mod chunk_load;
mod chunk_names;
mod chunk_read;
mod chunk_rows;
mod chunk_step;
mod complete;
mod file_current;
mod file_error;
mod file_excel;
mod file_forms;
mod file_load;
mod file_names;
mod file_notices;
mod file_pii;
mod file_plan;
mod file_prepare;
mod file_read;
mod file_registry;
mod file_rows;
mod file_sample;
mod file_step;
mod file_types;
mod held;
mod inputs;
mod leak;
mod load_error;
mod mask;
mod parts;
mod pii;
mod pii_kinds;
mod raw_error;
mod raw_load;
mod raw_reads;
mod raw_rows;
mod raw_scan;
mod raw_write;
mod registry;
mod registry_read;
mod retention;
mod room;
mod source_check;
mod stage5;
mod store_open;
mod unclassified;
mod watermarks;

pub use chunk_load::{LoadOutcome, Stores, TableLoad, load_table};
pub use complete::{CompleteRaw, OlderInput, last_complete};
pub use file_error::FileLoadError;
pub use file_load::{FileLoad, FileOutcome, FilePorts, load_files};
pub use file_registry::{FileRecord, FileStatus};
pub use held::{Detected, HeldColumn, PassedColumn, RequiredColumn};
pub use inputs::{
    Attach, CatalogSecrets, InputError, InputPorts, InputStores, KnownTable, LoadReport, Loadable,
    RawLoads, RawOffTable, RawRead, RunInputs, TableState, Wanted, declared_name, declared_names,
    known_tables, optional_tables, own_schedule, tables_of, tables_read,
};
pub use load_error::LoadError;
pub use mergus_adapter_ducklake::SqlCatalog;
pub use parts::{LOADS_FOLDER, PartFiles, prune_parts};
pub use raw_error::RawError;
pub use raw_load::{Watermarks, load_raw};
pub use raw_scan::measure_raw;
pub use raw_write::RawLoad;
pub use registry::{LOADS, LoadMode, LoadRecord, LoadResult, new_load_id};
pub use registry_read::{LastLoad, TableLoads, table_loads};
pub use retention::{
    DEFAULT_RETENTION, expire_raw, raw_off_sources, raw_retention, show_retention, source_retention,
};
pub use room::NoRoom;
pub use source_check::{
    AttachSource, ListedFile, Registry as TriggerRegistry, SourceCheck, TriggerCheck, check_source,
    check_source_in,
};
pub use stage5::{BytesScanned, Extraction, RawSnapshot};
pub use store_open::{
    RAW, attach_kind, catalog_connection, open_store, read_store, store_of, take_raw_snapshot,
    written,
};
pub use unclassified::UnclassifiedPii;
pub use watermarks::last_watermarks;

use file_names::RAW_COLUMNS;
