//! Load extracted rows into raw: chunks, files, resume and PII at load.
//!
//! It writes raw (MG-REQ-0511, MG-REQ-0512, MG-REQ-0515, MG-REQ-0518):
//!
//! - [`open_raw`] opens the DuckLake adapter of the raw zone with its catalog attached
//!   encrypted, and refuses an unencrypted catalog or a local one inside the project;
//! - [`write_raw`] writes one [`RawLoad`] into `raw.<source>__<table>__changes` and
//!   `raw.<source>__<table>` in one commit, with the source's native types and the metadata
//!   columns.
//!
//! It keeps the load registry and the retention of raw (MG-REQ-0513, MG-REQ-0514,
//! MG-REQ-0516, MG-REQ-0517):
//!
//! - [`load_raw`] writes a load into raw, then records it in `ops.loads` with
//!   [`record_load`], failed or not; [`load_raw_off`] records the extraction of a source with
//!   `raw = false` and writes nothing to raw; [`last_watermark`] is where the next load starts;
//! - [`expire_raw`] expires raw, as maintenance only, with [`raw_retention`]: the longest
//!   retention of the sources that keep raw, 30 days by default.
//!
//! [`load_table`] loads an incremental table by chunks, each a commit, records it only once
//! its last commit is done, and resumes an interrupted load from its last committed chunk
//! (MG-REQ-0412, MG-REQ-0413, MG-REQ-0415, MG-REQ-0418, MG-REQ-0420, MG-REQ-0143). It applies
//! the source's `[pii]` decisions to every chunk before raw is written (MG-REQ-1031), with
//! the key [`RunInputs::open`] resolves once, before any source is read (MG-REQ-1033.1).
//!
//! [`load_files`] loads a table of a `files` source: content decides what is read, each file
//! read is one commit, the current table is defined by file, `ops.load_files` records
//! every file considered, and `ops.raw_columns` the name each new raw column holds
//! (MG-REQ-0453 to MG-REQ-0459).
//!
//! Both pass the columns raw does not have, with no `[pii]` decision, through the PII
//! detector: one that looks personal never reaches raw and is a [`HeldColumn`], an `MG-1008`
//! warning; one that passes is a [`PassedColumn`] line of the report (MG-REQ-0406).
//!
//! [`RunInputs::open`] prepares what stage 5 extracts before any segment: the tables and seeds
//! the plan reads, from raw and ops, with the columns each gives the models that read it
//! (MG-REQ-0704, MG-REQ-0645, MG-REQ-0517). It gives the run cycle one [`Extraction`] per
//! table, the [`RawSnapshot`] the segments read and the [`BytesScanned`] of the plan.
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
mod file_current;
mod file_describe;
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
mod file_resume;
mod file_rows;
mod file_sample;
mod file_step;
mod file_types;
mod file_write;
mod held;
mod inputs;
mod leak;
mod load_error;
mod mask;
mod pii;
mod raw_error;
mod raw_load;
mod raw_open;
mod raw_reads;
mod raw_rows;
mod raw_scan;
mod raw_write;
mod registry;
mod registry_read;
mod retention;
mod source_check;
mod sql_catalog;
mod stage5;
mod unclassified;
mod watermarks;

pub use chunk_load::{LoadOutcome, Stores, TableLoad, finished_changes, load_table};
pub use file_error::FileLoadError;
pub use file_load::{FileLoad, FileOutcome, FilePorts, load_files};
pub use file_registry::{FileRecord, FileStatus};
pub use held::{Detected, HeldColumn, PassedColumn, RequiredColumn};
pub use inputs::{
    Attach, CatalogSecrets, InputError, InputPorts, InputStores, LoadReport, RawOffTable,
    RunInputs, catalog_connection, create_catalog_directory, written,
};
pub use load_error::LoadError;
pub use raw_error::RawError;
pub use raw_load::{Watermarks, load_raw, load_raw_off, load_raw_off_failed};
pub use raw_open::{
    RAW_ALIAS, attach_kind, open_ops, open_raw, raw_catalog, raw_snapshot, take_raw_snapshot,
};
pub use raw_scan::measure_raw;
pub use raw_write::{RawLoad, write_raw};
pub use registry::{
    LOADS, LoadMode, LoadRecord, LoadResult, last_watermark, new_load_id, record_load,
};
pub use registry_read::{LastLoad, TableLoads, table_loads};
pub use retention::{
    DEFAULT_RETENTION, expire_intermediates, expire_raw, raw_off_sources, raw_retention,
    show_retention, source_retention,
};
pub use source_check::{
    AttachSource, ListedFile, Registry as TriggerRegistry, SourceCheck, TriggerCheck, check_source,
    check_source_in,
};
pub use sql_catalog::SqlCatalog;
pub use stage5::{BytesScanned, Extraction, RawSnapshot};
pub use unclassified::UnclassifiedPii;
pub use watermarks::last_watermarks;

use file_names::RAW_COLUMNS;
use retention::keeps_raw;
