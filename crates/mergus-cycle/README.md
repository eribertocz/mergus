# mergus-cycle

Run one cycle: plan, compute and preview the models, when their schedule says.

## What it does

- Runs the cycle of a run (MG-REQ-0701): stage 1, `read_project`, reads the project and
  returns every error at once, grouped by file in the order of the layout (`project.toml`,
  `ids.toml`, `sources/`, `models/`, `macros/`, `lib/`, `seeds/`, `contracts/`, then the
  other files), each file's errors by line (MG-REQ-0702); a cycle between models, `.sql` or
  `.py`, is one error listing them in reference order (MG-REQ-0703). Stages 2 and 3,
  `plan_project`, plan it with `mergus-plan`; stage 4 is `mergus_plan::evaluate`.
  None of them reads or writes table data.
- `Run` keeps the work zone of a run. `Run::begin` deletes every scratch directory left in
  `.mergus/work/runs/`, creates `.mergus/work/runs/<run_id>/` and deletes incomplete
  candidates; the complete ones are the plan's available results, whose steps are `skip`
  (MG-REQ-0503.1). `Run::verify` checks the rows of those that are read (MG-REQ-0707.1).
  `Run::adopt` deletes the complete candidates the plan does not name (MG-REQ-0707.2) and
  returns the `Adopted` plan stage 5 needs.
- `Run::execute`, stage 5, runs the extractions in order, then each computed step once every
  step it reads has finished, at most the plan's `max_parallel` at once, sharing the
  machine (MG-REQ-0716); a `skip` step's result is its candidate (MG-REQ-0704). Each step runs its `ModelWork`, such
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
- Checks that raw and gold are separate stores, and reports `MG-0501` with the shared value
  when they are not (MG-REQ-0501).
- Stores the intermediates with `materialize = true` in the raw store (MG-REQ-0526), and
  previews a model or one of its steps (MG-REQ-0680).
- Runs the schedule of an environment (MG-REQ-0748): one tick a minute judges freshness and
  triggers and starts at most one run.
- Decides what an environment reuses from `prod`, and compares, promotes and rolls back its
  manifests (MG-REQ-1202, MG-REQ-1221 to MG-REQ-1226).

## What it does not

- The run cycle does not publish (stage 6 is
  `mergus-publish`), emit events or handle Ctrl-C: the CLI sets the
  token and emits `run_finished` from the `RunReport`: the exit code `Executed::exit_code`
  gives, or the catalog's for the error's code. It does not read `[limits]` or the flags, nor
  measure the DuckLake files the plan reads: the caller gives both. It does not
  kill a running Python child or interrupt a DuckDB segment mid-stream. It does not map the
  read project onto `ModelWork`s: the caller gives the work of each computed model and the
  extractions.
- It does not load raw: `mergus-load` gives it the extractions to run.
