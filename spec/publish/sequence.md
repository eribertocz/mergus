---
id: publish-sequence
title: The publication sequence of stage 6
crate: mergus-runtime
phase: "0.5"
status: draft
depends_on: [run-stages, contracts-manifest, quality-evaluation]
---

# Publication sequence

The manifest is the transaction. Data is written in versions that never change; publishing
is only moving the pointer to a small document that names the current version of each table.

### MG-REQ-0901 · Strict order

Stage 6 MUST run these steps in this order, stopping at the first failure:

1. Run the tests of every candidate (`quality/evaluation.md`).
2. Commit candidates to gold through the adapter and get the data version.
3. Run Menura's integrity checks on that version.
4. Build and commit summary tables.
5. Compute the tokens that changed.
6. Write `catalog_schema` if it changed, then `catalog_state`.
7. Write the manifest.
8. Move the environment pointer by compare-and-swap.

Step 3 runs every check of `integrity_checks` whose kind is not `summary`. The check of a summary
runs in step 4, right after that summary is built, because it compares the summary with its base.

- Kind: behavior
- Verify: test `mg_req_0901_publication_steps_in_order`
- Depends: MG-REQ-0247

### MG-REQ-0902 · All or nothing

A run MUST publish every table of its plan or none. Data committed in step 2 without a
manifest becomes garbage that maintenance removes after the retention.

1. MG-REQ-0902.1: rows committed by a run that never moves the pointer MUST NOT reach readers
   through a later publication, neither in a table the later run writes nor in one it keeps.
2. MG-REQ-0902.2: before step 2, stage 6 writes the pending record
   `envs/<environment>/pending`, atomically (MG-REQ-0246), under the catalog root. It is a JSON
   object with three members: `run_id`; `manifest_id`, the manifest the run builds on, or null
   before the first publication; and `tables`, the sorted names of every gold and summary table
   the run will commit. A successful pointer move (step 8) deletes the record. A failed run
   leaves it in place. Readers of the catalog ignore it.
3. MG-REQ-0902.3: before step 2, a run that finds a pending record restores each table the
   record lists to its current manifest. A table that manifest pins is read at its pinned
   version (`read_at`) and written back with `replace`. A table it does not name is written
   with `replace` and no rows. These writes join the run's own commit in step 2, and a
   restored table counts as written (MG-REQ-0142.1). The run's own pending record lists both
   its tables and the restored ones, so a crash before its commit loses nothing to restore.
4. MG-REQ-0902.4: in 0.5 this applies to level A, the only level whose adapter Mergus writes
   in 0.5. Levels B, C and C+ apply it with their adapters (MG-REQ-0913.1). A-ext and F tables
   are not written by Mergus.

- Kind: behavior
- Verify: test `mg_req_0902_run_publishes_all_or_nothing`
- Decision: 0066

### MG-REQ-0903 · State never lies

A published `catalog_state` MUST never describe data different from what the executor reads.
When Mergus cannot guarantee it, it MUST withdraw the evidence (omit the affected entries)
rather than publish it.

- Kind: behavior
- Verify: test `mg_req_0903_state_matches_executor_reads`

### MG-REQ-0904 · Rollback window

Gold versions referenced by a manifest inside the rollback window (default 7 days, set per
environment) MUST NOT be expired.

- Kind: behavior
- Verify: test `mg_req_0904_rollback_window_kept`
- Depends: MG-REQ-0288
