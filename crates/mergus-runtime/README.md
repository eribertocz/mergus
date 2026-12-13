# mergus-runtime

Run cycle and scheduling; wires ports to crates.

## What it does

- Turns the storage of each zone of `project.toml` (`[raw]`, `[gold]`, `[ops]`), as
  `mergus-project` has validated it, into what DuckLake needs, from `location` alone
  (MG-REQ-0521):

  | `profile` | Catalog | Data files | Clients |
  |---|---|---|---|
  | `local` | `ducklake:<location>/catalog.ducklake` | `<location>/data/` | one process |
  | `shared` | `ducklake:sqlite:<location>/catalog.sqlite` | `<location>/data/` | several local processes |
  | `cloud` | `ducklake:postgres:<value of the secret catalog>` | `<location>` | several, remote |

  `catalog` and `data_path` override the defaults (MG-REQ-0521.2). The catalog names the one
  extension it needs besides `ducklake`: `sqlite` or `postgres` (MG-REQ-0521.3).
- Checks that raw and gold are separate stores, and reports `MG-0501` with the shared value
  when they are not (MG-REQ-0501).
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
  value of the committed rows as `watermark_after`, the rows read as `rows` and, after a
  compare, its time as `deletes_checked_at`, NULL otherwise. A key read twice across the
  chunks is `MG-0504`, recorded `failed`; readers see only loads recorded `ok`. A load id of `__changes` with no `ops.loads` row is resumed with the
  same id after its largest key, or only recorded when its last commit was made; without
  `key` it is ignored and the table read again.
  `finished_changes` gives the rows of `__changes` readers see.
- Loads a table of a `files` source with `load_files` (MG-REQ-0453 to MG-REQ-0459): new content
  only, one commit per file, through DuckDB limited to the location; `_source_file` and
  `_source_row` follow the columns; the current table is by file; `ops.load_files` records each
  file, `ops.raw_columns` the file's name of each new raw column (MG-REQ-0455).
- Runs the cycle of a run (MG-REQ-0701): stage 1, `read_project`, reads the project and
  returns every error at once, grouped by file in the order of the layout (`project.toml`,
  `ids.toml`, `sources/`, `models/`, `macros/`, `lib/`, `seeds/`, `contracts/`, then the
  other files), each file's errors by line (MG-REQ-0702); a cycle between models, `.sql` or
  `.py`, is one error listing them in reference order (MG-REQ-0703). Stages 2 and 3,
  `plan_project`, plan it with `mergus-plan`; stage 4 is `mergus_plan::evaluate`.
  None of them reads or writes table data.
- `Run` keeps the work zone of a run. `Run::begin` deletes every scratch directory left in
  `.mergus/work/runs/`, creates `.mergus/work/runs/<run_id>/` and deletes incomplete
  candidates; the complete ones are the plan's available results, so their steps are `skip`
  with `result_available` (MG-REQ-0503.1, MG-REQ-0707.1). `Run::adopt` deletes the complete
  candidates the plan does not name (MG-REQ-0707.2) and returns the `Adopted` plan stage 5
  needs.
- `Run::execute`, stage 5, runs the extractions in order, then each computed step once every
  step it reads has finished, at most the plan's `max_parallel` at once; a `skip` step runs
  nothing and its input is its candidate (MG-REQ-0704). Each step runs its `ModelWork`, such
  as `SqlWork`, one DuckDB segment, into its scratch directory; the rows are then copied into
  `.mergus/work/candidates/<fingerprint>/result.arrow.tmp` and renamed to `result.arrow`, and
  the candidate is complete once `complete.json`, with its fingerprint, run id and rows, is
  written to `complete.json.tmp` and renamed (MG-REQ-0705.1). Nothing else reads the
  candidates (MG-REQ-0705.2). A failure of a candidate is `MG-0704`, of the scratch
  directory `MG-0508`.
- A `CancelToken` is checked before each extraction and each segment, and between the batches
  copied into a candidate; a cancelled stage 5 ends `Cancelled`, exit code 7.
- `Run::begin_with_limits` takes the run's `Limits`, already the smaller of `[limits]` and the
  flags, and a `Clock`. Stage 5 checks the bytes the plan reads, `Work::bytes_scanned`, before
  anything runs; the wall time from the run's start before each segment and each batch; and
  the rows written before each batch, stopping before the batch that would cross the limit. A
  stop is `RunError::Limit`, `MG-0705`, naming the limit, its value and the amount reached
  (MG-REQ-0718).
- `Run::finish`, the finalizer, deletes the incomplete candidates and the scratch directory
  whether the run succeeded, failed, was cancelled or stopped by a limit, keeps the complete
  candidates, and returns the `RunReport`: the run's outcome, with its error code, and the
  finalizer's own failures as warnings after it. A `Run` dropped without `finish` is finalized
  on drop. Notifications are a no-op (MG-REQ-0503.1, MG-REQ-0708, MG-REQ-0709).
- Runs the tests of the candidates in step 1 of stage 6 with `test_candidates`, before the
  commit to gold (MG-REQ-0811): one query per table, then up to three keys of each failing
  row-level test, each result given to the caller as a `quality_result`. A failing test
  without prefix or with `block` stops `publish` with `MG-0804` (exit code 2), naming the
  test, the model, the failing and total rows, the example keys and the manifest that stays
  visible (MG-REQ-0803, MG-REQ-0816); a failing `warn` test publishes, and the table's
  `quality` entry is `warned` with its counts.
- Sets each table's `quality` (MG-REQ-0819): its own counts, kept from the previous manifest
  when not recomputed, and `warned` while it or a gold table upstream through
  `Stage6::lineage`, of any layer, warns; otherwise `passed`.
- Checks the schema gate of stage 4 with `schema_gate` (MG-REQ-0232): a candidate
  `catalog_schema` that differs from the published one is validated by Menura `validate`
  with the current model, through `mergus-menura`; every error, and every `W0*` warning the
  report of the published schema lacks with the same code and location, is an `MG-0209`
  error of the gate (exit code 5). With nothing published, every `W0*` warning is new.
  When `RunPublication::force_schema` is given, those errors do not block: they go to its
  `SchemaForce` and the publication goes on; a gate that cannot decide still fails
  (MG-REQ-0233).
- Runs Menura's integrity checks with `run_checks`, every check whose kind is not `summary`,
  on a session where `pin_sources` makes each source name read the version the manifest
  being built pins, with the check's SQL unchanged and each parameter bound by `position`
  (`time_zone` to `UTC`). A check passes on zero rows; only the number of rows it returns is
  reported, as `failing_rows` of its `quality_result`, and no row is kept (MG-REQ-0234). A
  check whose query errors, or runs past `CHECK_TIME_LIMIT` (10 minutes) and is cancelled, is
  omitted from the results `catalog_state` lists and reported as an `MG-0210` warning (exit
  code 0) naming the check, its relation and the cause; the rest still run (MG-REQ-0235).
  With `Stage6::strict_integrity`, from `strict_integrity` of `project.toml`, a check that
  returned rows stops `publish` after step 3 with `MG-0805` (exit code 2), naming each
  failed check, its relation and its row count; an omitted check never blocks (MG-REQ-0805).
- Asserts INV-01 before the manifest is written: the manifest has one entry per table of the
  plan, and every table and catalog read at a version is read at the version committed in
  step 2. A violation stops `publish` with `PublishError::Invariant`, `MG-1304`, an internal
  error, and nothing is published (MG-REQ-0140). The invariants of publication run under the
  simulator in `tests/invariants/` (MG-REQ-0140, MG-REQ-0706, MG-REQ-0147, MG-REQ-0144,
  MG-REQ-0525).

## What it does not

- It does not check the keys of a zone: the schema of `mergus-project` rejects an unknown
  key or profile, a missing `profile` or `location`, and a `cloud` zone without a `catalog`
  secret reference.
- It reads no secret: a `cloud` catalog's connection value is given resolved. The caller
  gives the version of the table's last commit and the watermarks of each load.
- It does not expire raw during a run: `expire_raw` is maintenance work (MG-REQ-0513).
- `write_raw` does not detect deletes: its load carries the keys found deleted. `load_table`
  has `mergus-source` detect them.
- The current table is rewritten in full at each load.
- It builds no summary and runs no check of kind `summary` before phase 0.6
  (MG-REQ-0237.3).
- The run cycle does not publish (stage 6), emit events or handle Ctrl-C: the CLI sets the
  token and emits `run_finished` from the `RunReport`: the exit code `Executed::exit_code`
  gives, or the catalog's for the error's code. It does not read `[limits]` or the flags, nor
  measure the DuckLake files the plan reads: the caller gives both. It does not
  kill a running Python child or interrupt a DuckDB segment mid-stream. It does not map the
  read project onto `ModelWork`s: the caller gives the work of each computed model and the
  extractions.
