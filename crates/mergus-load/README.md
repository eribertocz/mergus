# mergus-load

Load extracted rows into raw: chunks, files, resume and PII at load.

## What it does

- Opens the store of a project with `open_store`, to write, or `read_store`, only to read
  (MG-REQ-0532). Raw is its schema `raw`. Whether its files are encrypted is what the project says
  (MG-REQ-0543).
- Writes one load of a declared table with `load_raw`, in one commit with its row of
  `mergus.loads` (MG-REQ-0518.1, MG-REQ-0542):

  | Table | Holds | Write |
  |---|---|---|
  | `raw.<table>__changes` | every version, and each detected delete with the last known values | `append` |
  | `raw.<table>` | the current, not deleted row per key; without `key`, the rows of the latest load | `replace` |

  Both keep the source's columns with their native types (MG-REQ-0511), followed by
  `_load_id VARCHAR`, `_extracted_at TIMESTAMPTZ`, `_deleted BOOLEAN` and
  `_deleted_at TIMESTAMPTZ` (MG-REQ-0512). A load that returns a key twice fails with
  `MG-0504` and writes nothing (MG-REQ-0518.3).
- Marks every load in the table `mergus.loads` of the store, in the commit of its rows: rows without
  a mark, or a mark without rows, cannot exist (MG-REQ-0542). A failed load is marked with
  `result = 'failed'`, 0 rows, an unchanged watermark and its code. A source with `raw = false` writes
  nothing in the store (MG-REQ-0517). `new_load_id` makes the load id, a UUID version 7.
- Gives the retention of each source, 30 days unless it sets `retention`, and expires
  the store with the longest of the sources that keep raw (MG-REQ-0516), through the
  adapter's `expire`.
- Loads a table with `load_table` in one commit (MG-REQ-0469, MG-REQ-0412, MG-REQ-0413,
  MG-REQ-0415, MG-REQ-0420). Each chunk is a part, a file of the work folder, with the rows that
  differ from the current row of their key and the rows the delete column marks deleted. The commit
  appends them to `__changes`, with the deletes of a due `compare`, brings the current table up to
  date and writes the row of `mergus.loads`: the largest incremental value the source held before
  the first chunk as `watermark_after`, which is kept beside the parts (MG-REQ-0465), the rows read
  as `rows` and, after a compare, its time as `deletes_checked_at`, NULL otherwise. A key read twice
  is `MG-0504`. A load that was interrupted goes on with the same id after its last part; without
  `key` the table is read again. The parts go when the load is in the store, when the table is no
  longer declared and when what it reads changed. Before it reads, the disk must have the room of
  its estimate (`MG-0429`).
- Loads a table of a `files` source with `load_files` (MG-REQ-0453 to MG-REQ-0459): new content
  only, each file a part and one commit for all, through DuckDB limited to the location; `_source_file` and
  `_source_row` follow the columns; the current table is by file; `mergus.load_files` records each
  file, `mergus.raw_columns` the file's name of each new raw column (MG-REQ-0455).
- Applies the `[pii]` decisions of the source to every chunk and file before raw is written
  (MG-REQ-1031); a new column that looks personal never reaches raw and is an `MG-1008`
  warning (MG-REQ-0406).
- Prepares what stage 5 extracts with `RunInputs`: the store opened once, one `Extraction`
  per table of the plan, then the snapshot of the store every segment reads and the bytes it holds
  (MG-REQ-0704, MG-REQ-0718.2).
- Answers a `source` trigger of the schedule with `check_source`: whether the source has data
  that raw does not (MG-REQ-0733.4).

## What it does not

- `open_store` reads no secret: it is given the value of a PostgreSQL catalog, which
  `catalog_connection` resolves from its reference. The caller gives the version of the
  table's last commit and the watermarks of each load.
- It does not expire raw during a run: `expire_raw` is maintenance work (MG-REQ-0513).
- `load_raw` does not detect deletes: its load carries the keys found deleted. `load_table`
  has `mergus-source` detect them.
- The current table is rewritten in full at each load.
- It runs no model: `mergus-cycle` runs the extractions, then the steps that read raw.
- It does not extract: `mergus-source` reads databases and files.
