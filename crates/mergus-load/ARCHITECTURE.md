# mergus-load architecture

## Main types

| Item | Role |
|---|---|
| `store_of`, `open_store`, `read_store` | The store of a project, its adapter to write it, and the same only to read (MG-REQ-0532) |
| `RawLoad` | The rows one load extracted from one table, and the keys it found deleted |
| `load_raw` | Writes a `RawLoad` into `__changes` and the current table with its row of `mergus.loads`, in one commit |
| `Watermarks` | The watermarks before and after a load, in text |
| `LoadRecord`, `LoadMode`, `LoadResult` | A row of `mergus.loads`, its `mode` and its `result` |
| `new_load_id` | A UUID version 7 from the `Clock` and `Random` ports |
| `source_retention`, `raw_retention` | The retention of a source, and of raw |
| `expire_raw` | Expires the store with `raw_retention`; maintenance only |
| `raw_off_sources`, `keeps_raw` | The sources with `raw = false` |
| `RawError` | Why the store could not be opened or written, with its code |
| `load_table`, `TableLoad`, `Stores`, `LoadOutcome` | An incremental load by chunks, resumed when interrupted |
| `LoadError` | Why `load_table` failed, with its code |
| `table_loads`, `TableLoads`, `LastLoad` | The last load of a table and the ids of its recorded loads |
| `load_files`, `FileLoad`, `FilePorts`, `FileOutcome`, `FileLoadError` | A load of a file table (`MG-0416`; MG-REQ-0453 to MG-REQ-0459): plan by size, time and SHA-256, a part per file read, then `__changes`, the current table by file, `mergus.load_files` (`FileRecord`, `FileStatus`, `LOAD_FILES`) and `mergus.raw_columns` (`RAW_COLUMNS`, MG-REQ-0455.4, `MG-0419`) with `mergus.loads` in one commit |
| `RunInputs`, `InputPorts`, `InputStores`, `CatalogSecrets`, `InputError` | What stage 5 extracts, opened before any segment |
| `Extraction`, `RawSnapshot`, `BytesScanned` | The work `RunInputs` gives stage 5, each run once by the cycle |
| `SqlCatalog` | The store a segment attaches, with the name errors give it |
| `check_source`, `TriggerCheck`, `SourceCheck`, `ListedFile` | The check of a `source` trigger (MG-REQ-0733.4) |

## Data flow

`RunInputs::open` opens the store, then gives one extraction per table the plan reads. Each
extraction asks `mergus-source` for chunks or files, applies the `[pii]` decisions, refuses the
columns nobody classified, keeps what it read in the work folder, and commits its rows with their
mark. A table that fails stops no other (MG-REQ-0753). Once all ran, the
snapshot of the store is taken and its adapter closed, so that the segments attach it read-only.

## Writing raw

1. `open_store` attaches the store under one name through `DuckLakeAdapter`, encrypted when the
   project says so. An error names the catalog by its file or its secret reference, never by its
   connection value.
2. `load_raw` adds the metadata columns to the load's rows. For a table with `key` it then:
   - checks that no key repeats, comparing keys in Arrow's row format;
   - reads the current table at the version of the table's last commit;
   - keeps the rows whose key the load neither returned nor found deleted;
   - turns the current rows found deleted into delete rows with the load's metadata.
   It appends the load's rows and the delete rows to `__changes`, replaces the current table,
   appends the row of `mergus.loads`, and commits. Rows read back are cast to the raw schema by column name.

## The load registry

1. `load_raw` takes the time of the end of the load from the `Clock`, so `duration_ms` runs from the
   load's `_extracted_at` to it. Its `mode` is `incremental` when the table has `incremental` and the
   load starts from a watermark, `full` otherwise.
2. The row is in the commit of the rows (MG-REQ-0542.1). When that commit fails, nothing of the load
   is in the store; a second commit records the failure with the error's code.
3. Operations holds a copy of the row, written by `mergus-ops`; nothing decides by it.

## Loads by chunks

1. `load_table` reads `mergus.loads` for the table's last row, its watermark and
   `deletes_checked_at`, and the ids of its recorded loads. The folder of the table in
   `loads/<environment>` of the work folder says whether a load of it was interrupted: its id, its
   start, its bound and what it reads. For a table with `key` whose reading did not change it is
   gone on from: same load id, same `_extracted_at`, and the read starts after the largest key of
   its last part. Otherwise its files are deleted and the load begins (MG-REQ-0469.2 to 0469.4).
2. Each chunk is compared with the current table at the start of the load: a row whose source
   columns equal the current row of its key is dropped; a deleted row whose key is not
   current is dropped too, since it changes nothing. What is left is written as a part, whole or
   not at all, then the reader is told. Nothing of it is in the store.
3. The commit reads the parts back one by one, so the rows of an interrupted load count. The rows
   of the load's keys leave the current table and its rows that are not deletes enter it. A due
   `compare` runs on them; its deletes, less those the load already holds, are appended with
   `_deleted = true`, and their keys leave the current table.
4. `watermark_after` is the bound of the load, or the previous watermark when the source had no
   value. The row of `mergus.loads` is in the same commit, and the parts are deleted after it.
5. A failure is recorded as `failed` with its code in a commit of its own, `MG-0411` among them;
   the row of the load takes its place when a later one goes on from its parts and ends well. A key
   read twice in the load is `MG-0504`, and its parts go (MG-REQ-0518.3).
6. `rows` is the rows read; `deletes_checked_at` is the load's start when it compared, else
   NULL; the last compare is the latest non-NULL value (MG-REQ-0415.3).

## Retention

`expire_raw` calls the adapter's `expire` with the versions given as live and a rollback
window of `raw_retention`: the longest `retention` of the sources without `raw = false`, or
30 days. Retentions are read as `<n>m`, `<n>h` or `<n>d`, the form the source schema checks.

## Dependencies

- `mergus-source`: `DeclaredTable`, raw names (MG-REQ-0387.2), what `load_table` reads and deletes.
- `mergus-adapter`, `mergus-adapter-ducklake`: the `StorageAdapter` contract; the store
  of a project and its adapter.
- `mergus-security`: the PII detector, pseudonyms and masks, and the secrets of catalogs.
- `mergus-catalog`: `Lease`; `mergus-ops`: the rows of its tables.
- `mergus-plan`, `mergus-project`: the plan and the read project the inputs come from.
- `mergus-ports`: the `FileSystem`, `Database`, `Clock` and `Random` ports.
- `arrow`: raw's record batches, keys and filters; `serde_json`: tokens; `thiserror`: errors.
- Dev-dependencies only: `mergus-cycle`, which runs the extractions in a whole cycle;
  `mergus-sim`, the simulated ports; `mergus-ports` with `real`.
