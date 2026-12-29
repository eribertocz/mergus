---
id: run-stages
title: The six stages of a run, failure semantics and resuming
crate: mergus-cycle
phase: "0.4"
status: draft
depends_on: [architecture-invariants]
---

# Stages

```
1 Read ─► 2 Resolve ─► 3 Plan ─► 4 Verify ─► 5 Execute ─► 6 Publish
└──────────── no data touched ───────────┘   └──── with data ────┘
```

| Stage | Input | Output | Crate |
|---|---|---|---|
| 1 Read | Project files | Read project in canonical form | `mergus-project` |
| 2 Resolve | Read project, current catalog, Menura documents, adapter capabilities, source schemas | Resolved project: references, types, levels | `mergus-plan` |
| 3 Plan | Resolved project, previous fingerprints, input versions | Plan | `mergus-plan` |
| 4 Verify | Plan | Approved plan or errors (`run/gates.md`) | `mergus-plan` |
| 5 Execute | Approved plan | Candidates in work | `mergus-cycle` |
| 6 Publish | Candidates | New gold version, catalog, manifest, pointer | `mergus-publish` |

### MG-REQ-0701 · Stages have defined inputs and outputs

Each stage MUST be a function from its input to its output as in the table, testable alone.
Stages 1 to 4 MUST NOT read or write table data; stage 2 MAY read metadata only.

From phase 0.10 loading is a stage of its own that comes first and needs none of the models (MG-REQ-0756), and the models are planned on the raw that it leaves.

- Kind: behavior
- Verify: test `mg_req_0701_stages_one_to_four_touch_no_data`
- Decision: 0201

### MG-REQ-0702 · Read finds every error at once

Stage 1 MUST report every error it finds in one pass, grouped by file, not stop at the first:

1. MG-REQ-0702.1: the groups follow the layout order of the files: `project.toml`, `ids.toml`,
   `sources/`, `models/`, `macros/`, `lib/`, `seeds/` (the last three until phase 0.10), `contracts/`, then any other file, as
   the tree of `project/layout.md` lists them. The errors of one file keep the order in which
   the file states them.

- Kind: behavior
- Verify: test `mg_req_0702_all_errors_reported_together`
- Decision: 0201

### MG-REQ-0703 · No cycles

A cycle between models MUST be an error listing the models of the cycle in order.

- Kind: behavior
- Verify: test `mg_req_0703_cycle_reported_in_order`

### MG-REQ-0704 · Execute follows the plan

Stage 5 MUST execute the approved plan exactly, taking no new decisions. Extraction runs
first, then segments in topological order with independent branches in parallel:

1. MG-REQ-0704.1: a segment starts only when every segment it reads has finished, and at most
   the plan's `max_parallel` segments run at once. A step whose action is `skip` runs nothing.
   Its result is the candidate or the stored result the plan names.
2. MG-REQ-0704.2: the extraction extracts only the raw tables and seeds that the inputs of
   the plan's steps name, `compute` and `skip` alike, compared in lowercase. A plan that reads
   a raw table or a seed in a project that declares no `[raw]` zone, or no `[ops]` zone, is a
   validation error with the next free `MG-07xx` code and exit code 1, naming the missing
   zone, before anything is extracted. From phase 0.10 there are no seeds and no zones to declare, this error ends, and
   what is loaded is what MG-REQ-0757.1 says.
3. MG-REQ-0704.3: after the extraction and before any segment, stage 3 is done once more on the
   same project with the new raw tokens (MG-REQ-0711.1) and, from phase 0.10, the periods
   their rows touch (MG-REQ-0650.1). That plan is the one executed, kept and written in
   `plan_ready`. It has the models, steps, storage and gates of the first; only fingerprints,
   `action`, `reason` and periods may differ. Stage 4 is not repeated.

- Kind: behavior
- Verify: test `mg_req_0704_execution_matches_plan`
- Decision: 0148, 0201

### MG-REQ-0705 · Candidates are invisible

Results of stage 5 MUST be stored in work as candidates identified by fingerprint, invisible
outside the run:

1. MG-REQ-0705.1: a candidate lives in `.mergus/work/candidates/<fingerprint>/`. It is complete
   only when its last file, `complete.json`, exists. That file is written to a temporary name
   and renamed, and it holds the fingerprint, the run id and the row count. A candidate
   without it is incomplete. From phase 0.8, a candidate is written under the run's scratch
   directory, `.mergus/work/runs/<run_id>/candidates/<fingerprint>/`, and moved into
   `.mergus/work/candidates/` by one rename once `complete.json` exists, so that directory
   holds only complete candidates and an incomplete one is part of a run's scratch.
2. MG-REQ-0705.2: "invisible" means that no catalog attaches a candidate and no command lists
   it. Only stages 5 and 6 read candidates.

- Kind: behavior
- Verify: test `mg_req_0705_candidates_invisible`

### MG-REQ-0706 · Failure semantics

A failure in stages 1–4 MUST leave everything unchanged, but for the tables that were loaded
(from phase 0.10, MG-REQ-0756). A failure in stage 5 MUST leave gold,
catalog and manifests unchanged and keep complete candidates for resuming. A failure in stage
6 before the pointer moves MUST leave the previous manifest current. The pointer move itself
is atomic.

- Kind: behavior
- Verify: test `mg_req_0706_failure_at_each_stage`
- Phase: 0.5
- Depends: MG-REQ-0102
- Decision: 0201

### MG-REQ-0707 · Resume by fingerprint

A retried run MUST compute a new plan and reuse every candidate in work and every committed
raw load whose fingerprint or `load_id` matches, so that finished work is not repeated:

1. MG-REQ-0707.1: at the start of a run, incomplete candidates are deleted, except those of a
   live run (MG-REQ-0503.3). The fingerprints of the complete ones are given to the plan as
   available results, so a matching step is `skip` with reason `result_available`. The rows of
   a result are read, and checked against its checksum, only when a step to compute, a test or a
   publication reads them; one that does not match is deleted and its model is computed. `plan`
   and `ls` read no rows of a result.
2. MG-REQ-0707.2: after the plan is built, a complete candidate is deleted when its model is
   no longer in the project or has a newer complete candidate, so a run of some models keeps the
   results of the others. It is deleted only when no other run of the project is alive
   (MG-REQ-0503.3); otherwise it
   is kept for a later run to delete.

- Kind: behavior
- Verify: test `mg_req_0707_retry_reuses_finished_work`
- Depends: MG-REQ-0143
- Decision: 0163

### MG-REQ-0708 · Cancellation

On cancellation, Mergus MUST stop segments, close readers and connections, keep candidates
useful for resuming, delete other temporary files, and exit with code 7:

1. MG-REQ-0708.1: cancellation is a token that the CLI sets on Ctrl-C (SIGINT, or the console's
   Ctrl-C event on Windows). Stage 5 checks it before each segment and between batches, and it
   kills any child process that is running.
2. MG-REQ-0708.2: complete candidates are kept. Incomplete candidates and the run's scratch
   directory are deleted. The run ends with a `run_finished` event and exit code 7.

- Kind: behavior
- Verify: test `mg_req_0708_cancel_cleans_and_exits_7`

### MG-REQ-0710 · The run and backfill commands

`mergus run [<selection>]` MUST run stages 1 to 5 for the selected models, and `mergus
backfill <model> --from <date> [--to <date>]` MUST do the same with the backfill of
MG-REQ-0657:

1. MG-REQ-0710.1: both take the selection, `--max-wall-time`, `--max-rows-written`,
   `--max-bytes-scanned`, `--idempotency-key` and `--json`, as `plan` does for what they share,
   and from phase 0.8 `--retries-left` (MG-REQ-0736.2).
   An error in stages 1 to 4 is reported like `plan`'s and exits with code 1. Nothing is executed
   then, and from phase 0.10 nothing but the loads (MG-REQ-0756.1).
2. MG-REQ-0710.2: stage 5 writes events as it runs: `plan_ready`, which carries every step's
   action and reason; then, for each computed step, `step_started` and `step_finished`, with
   `step_id` the step's fingerprint, `engine` its segment's engine, `rows` the rows written to
   its candidate and `bytes` the size of the candidate's rows file; then `run_finished`. A
   `skip` step has no step events. The exit code is 0 when every step succeeded or was
   skipped, the exit code of the failing step's error code when a step failed, and 7 when
   cancelled. A step whose engine rejects the user's SQL at execution fails with the next free
   `MG-07xx` code, the area of this rule (MG-REQ-1335.3), and exit code 1, naming the model and
   the engine's message.
3. MG-REQ-0710.3: a run ends with stage 6 when every step succeeded or was skipped
   (MG-REQ-0719). A run with a failed or cancelled step publishes nothing and keeps its
   candidates in work (MG-REQ-0706).
4. MG-REQ-0710.4: Ctrl-C sets the run's cancel token (MG-REQ-0708.1). A second Ctrl-C does not
   skip the finalizer.

From phase 0.10 the engine's message of .2 is subject to MG-REQ-1038.2.

- Kind: behavior
- Verify: test `mg_req_0710_run_executes_into_candidates`
- Decision: 0201

### MG-REQ-0719 · Run publishes

When every step of stage 5 succeeded or was skipped, `mergus run` and `mergus backfill` MUST
run stage 6 (`publish/sequence.md`) on the run's candidates:

1. MG-REQ-0719.1: the tables stage 6 writes are the gold models of the project
   (MG-REQ-0103), each at its published name `gold.<schema>.<table>`, from phase 0.10 `gold.<table>`. Every other gold model
   the current manifest names is kept. From phase 0.10 the stored models of the other schemas are written with them (MG-REQ-0906). A raw or intermediate model is never written to gold
   and never named in `catalog_schema` or `catalog_state`.
2. MG-REQ-0719.2: the tests, integrity checks, summaries, `catalog_schema` and `catalog_state`
   of stage 6 are built by Mergus from the project and its Menura inputs. No step of stage 6
   is left to a caller.
3. MG-REQ-0719.3: a failure in stage 6 ends the run with the exit code of its error and
   `run_finished` with status `failed`. The human output of a successful run names the
   manifest it published.
4. MG-REQ-0719.4: the Menura inputs are the project's Ossie model: the file under the
   project's `ossie/` that `ossie/latest` names (MG-REQ-0231). `ossie/latest` is a UTF-8 text
   file holding that file's name relative to `ossie/`, surrounding whitespace ignored. Stage 6
   passes it to every
   Menura command of MG-REQ-0230. A run that would publish and finds no `ossie/latest`, or
   finds one that names no file, ends in stages 1 to 4 with the next free `MG-07xx` code and
   exit code 1. Nothing is executed then. From phase 0.10 a project with no semantic model at all
   publishes as MG-REQ-0751 says.
5. MG-REQ-0719.5: stage 6 is skipped, and the human output says nothing was published, when
   the project declares no `[gold]` (until phase 0.10) or has no gold model. Stages 1 to 5 run as in
   MG-REQ-0710, and no Ossie model is required.
6. MG-REQ-0719.6: in 0.5, a `[gold]` of kind `cloud` in a run that would publish ends in
   stages 1 to 4 with the next free `MG-07xx` code and exit code 1, saying that this release
   does not publish to it. Nothing is executed then.

- Kind: behavior
- Verify: test `mg_req_0719_run_publishes_gold`
- Phase: 0.5
- Depends: MG-REQ-0710, MG-REQ-0901
- Decision: 0068, 0070, 0201

### MG-REQ-0709 · Finalizer always runs

Whether a run succeeds or fails, Mergus MUST clean work files not useful for resuming, write
the run report and send notifications:

1. MG-REQ-0709.1: the finalizer runs once at the end of every run: succeeded, failed, cancelled
   or stopped by a limit. It deletes the run's scratch directory and its own incomplete
   candidates (MG-REQ-0503.1, MG-REQ-0705.1), then releases the run's lock (MG-REQ-0503.3). It
   never deletes a complete candidate nor anything of another run.
2. MG-REQ-0709.2: the run report is the `run_finished` event, with the exit code and, when the
   run failed, its error code. A failure of the finalizer itself never hides the run's own
   error. It is reported as a warning after it. A step that fails after the journal is loaded
   with `run_finished` (MG-REQ-1102.6: removing the lease, the scratch directory or the run
   lock) is not journaled and is no event, because the stream ends with `run_finished`
   (MG-REQ-0260): its warning is printed for a person on standard error, after `run_finished`
   in human mode, and with `--json` too.
3. MG-REQ-0709.3: notifications are a no-op until a phase adds them.

- Kind: behavior
- Verify: test `mg_req_0709_finalizer_runs_on_failure`

### MG-REQ-0718 · Run limits

A run MUST accept limits on wall time, rows written and bytes scanned, from `project.toml` or
the command line, the stricter one winning. Before a limit is exceeded the run MUST stop the
step, publish nothing, and end with a typed error naming the limit:

1. MG-REQ-0718.1: the limits are `[limits] wall_time`, `rows_written` and `bytes_scanned` in
   `project.toml`, and the flags `--max-wall-time`, `--max-rows-written` and
   `--max-bytes-scanned`. A wall time is a string of a positive integer and a unit, `s`, `m` or
   `h` (`"90s"`, `"30m"`, `"2h"`); rows and bytes are positive integers (the flags' schema type
   is `string` for the first and `integer` for the others). An invalid value is an invalid
   command line or configuration (MG-REQ-0297). When a file value and a flag value are both
   set, the smaller one applies.
2. MG-REQ-0718.2: bytes scanned are the sum of the sizes of the DuckLake files the plan's
   steps read, data files and delete files alike, at the raw snapshot the segments read
   (MG-REQ-0704). They are checked once, after the extractions and before the first segment.
   A table with no files at that snapshot counts 0, and a `raw = false` source counts 0.
   Rows written are counted per batch, and the run stops before it writes the batch that
   would cross the limit. Wall time is measured from the run's start, and checked before each
   segment and between batches.
3. MG-REQ-0718.3: a limit stop takes the next free `MG-07xx` code and exit code 1. It names the
   limit, its value and the amount reached, and it goes through the finalizer like any failure.

- Kind: behavior
- Verify: test `mg_req_0718_run_stops_at_limit_without_publishing`
- Decision: 0010, 0056

### MG-REQ-0751 · A project without metrics publishes

A project whose `ossie/` directory is absent or empty has no semantic model, and MUST publish its gold
tables without Menura:

1. MG-REQ-0751.1: Mergus neither looks for Menura, nor runs it, nor downloads it. The schema gate
   (MG-REQ-0232), step 3 and step 4 of MG-REQ-0901 have nothing to check. Every test and gate of
   Mergus itself runs and blocks as always;
2. MG-REQ-0751.2: the publication writes the same documents in the same places, with the manifest
   of MG-REQ-0220, and `catalog_state` lists no integrity check and no summary;
3. MG-REQ-0751.3: files under `ossie/` without a valid `ossie/latest` are a model half set up: the
   run ends as MG-REQ-0719.4 says;
4. MG-REQ-0751.4: when the environment's current manifest has a `model_hash` and the project has no
   semantic model, `run`, `backfill` and `promote` stop before executing with their own next free
   `MG-07xx` code, exit code 1: the metrics would lose their protection. The hint names
   `ossie/latest` and, for `run`, `--force-schema --reason <text>`, which goes on and is recorded
   as MG-REQ-0233 says;
5. MG-REQ-0751.5: `run`, `plan` and `status` say in one line that the project has no metrics; it
   is neither a warning nor an error. Adding a model later needs no migration.

- Kind: behavior
- Phase: 0.10
- Verify: test `mg_req_0751_project_without_metrics_publishes`
- Depends: MG-REQ-0719, MG-REQ-0901, MG-REQ-0220
- Decision: 0173
