# mergus-load

Load extracted rows into raw: chunks, files, resume and PII at load.

## What it does

- Opens raw with `open_raw`: the DuckLake catalog is attached as `raw` with the `ENCRYPTED`
  option, with data inlining off, so every row lands in an encrypted Parquet file
  (MG-REQ-0515.1). A `local` or `shared` catalog inside the project is refused with `MG-0502`
  before anything is attached (MG-REQ-0515.2), and an existing unencrypted catalog with
  `MG-0503` (MG-REQ-0515.3).
- Writes one load of a declared table with `write_raw`, in one commit (MG-REQ-0518.1):

  | Table | Holds | Write |
  |---|---|---|
  | `raw.<source>__<table>__changes` | every version, and each detected delete with the last known values | `append` |
  | `raw.<source>__<table>` | the current, not deleted row per key; without `key`, the rows of the latest load | `replace` |

  Both keep the source's columns with their native types (MG-REQ-0511), followed by
  `_load_id VARCHAR`, `_extracted_at TIMESTAMPTZ`, `_deleted BOOLEAN` and
  `_deleted_at TIMESTAMPTZ` (MG-REQ-0512). A load that returns a key twice fails with
  `MG-0504` and writes nothing (MG-REQ-0518.3).
- Records every load in `ops.loads` (MG-REQ-0514) with `load_raw`, after the raw commit,
  through the adapter of the ops zone. A failed load, one refused with `MG-0504` too, is
  recorded with `result = 'failed'`, 0 rows, an unchanged watermark and its code.
  `load_raw_off` records the extraction of a source with `raw = false` as `raw_off` and writes
  nothing to raw (MG-REQ-0517). `new_load_id` makes the load id, a UUID version 7, and
  `last_watermark` gives the last recorded `watermark_after`, where the next load starts.
- Gives the retention of each source, 30 days unless it sets `retention`, and expires the
  shared raw catalog with the longest of the sources that keep raw (MG-REQ-0516), through the
  adapter's `expire`.
- Loads an incremental table by chunks with `load_table` (MG-REQ-0412, MG-REQ-0413,
  MG-REQ-0415, MG-REQ-0418, MG-REQ-0420): each chunk is a commit that appends to
  `__changes` the rows that differ from the current row of their key and the rows the delete
  column marks deleted; the last commit appends the deletes of a due `compare` and rewrites
  the current table; only then is the `ops.loads` row written, with the largest incremental
  value the source held before the first chunk as `watermark_after`, kept in
  `raw._load_bounds` for a load that is resumed (MG-REQ-0465), the rows read as `rows` and,
  after a compare, its time as `deletes_checked_at`, NULL otherwise. A key read twice across the
  chunks is `MG-0504`, recorded `failed`; readers see only loads recorded `ok`. A load id of
  `__changes` with no `ops.loads` row is resumed with the same id after its largest key, or
  only recorded when its last commit was made; without `key` it is ignored and the table read
  again. `finished_changes` gives the rows of `__changes` readers see.
- Loads a table of a `files` source with `load_files` (MG-REQ-0453 to MG-REQ-0459): new content
  only, one commit per file, through DuckDB limited to the location; `_source_file` and
  `_source_row` follow the columns; the current table is by file; `ops.load_files` records each
  file, `ops.raw_columns` the file's name of each new raw column (MG-REQ-0455).
- Applies the `[pii]` decisions of the source to every chunk and file before raw is written
  (MG-REQ-1031); a new column that looks personal never reaches raw and is an `MG-1008`
  warning (MG-REQ-0406).
- Prepares what stage 5 extracts with `RunInputs`: raw and ops opened once, one `Extraction`
  per table of the plan, then the snapshot of raw every segment reads and the bytes it holds
  (MG-REQ-0704, MG-REQ-0718.2).
- Answers a `source` trigger of the schedule with `check_source`: whether the source has data
  that raw does not (MG-REQ-0733.4).

## What it does not

- `open_raw` reads no secret: it is given the value of a `cloud` catalog, which
  `catalog_connection` resolves from its reference. The caller gives the version of the
  table's last commit and the watermarks of each load.
- It does not expire raw during a run: `expire_raw` is maintenance work (MG-REQ-0513).
- `write_raw` does not detect deletes: its load carries the keys found deleted. `load_table`
  has `mergus-source` detect them.
- The current table is rewritten in full at each load.
- It runs no model: `mergus-cycle` runs the extractions, then the steps that read raw.
- It does not extract: `mergus-source` reads databases and files.
