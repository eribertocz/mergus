---
id: publish-sequence
title: The publication sequence of stage 6
crate: mergus-publish
phase: "0.5"
status: draft
depends_on: [run-stages, contracts-manifest, quality-evaluation]
---

# Publication sequence

What is stored of intermediate and gold enters the store in one transaction (MG-REQ-0906). The manifest, a small document, then names the current version of each table for
its readers.

### MG-REQ-0901 · Strict order

Stage 6 MUST run these steps in this order, stopping at the first failure:

1. Run the tests of every candidate (`quality/evaluation.md`), then the schema gate
   (MG-REQ-0232, MG-REQ-0720.2) on the `catalog_schema` described from the candidates.
2. Commit candidates to gold through the adapter and get the data version.
3. Run Menura's integrity checks on that version.
4. Build and commit summary tables.
5. Compute the tokens that changed.
6. Write `catalog_schema` if it changed, then `catalog_state`.
7. Write the manifest.
8. Move the environment pointer by compare-and-swap.

Step 3 runs every check of `integrity_checks` whose kind is not `summary`. The check of a summary
runs in step 4, right after that summary is built, because it compares the summary with its base.
Step 4 builds the summaries as MG-REQ-0237 states; it does nothing when the publication has none.

From phase 0.10 the order is 1, 4, 3 and 2: the summaries are built and every check is run on the candidates, and what is
ready is committed once (MG-REQ-0906).

- Kind: behavior
- Verify: test `mg_req_0901_publication_steps_in_order`
- Depends: MG-REQ-0247
- Decision: 0088, 0201

### MG-REQ-0902 · All or nothing

A run MUST publish every table of its plan or none. Data committed in step 2 without a
manifest becomes garbage that maintenance removes after the retention.

1. MG-REQ-0902.1: rows committed by a run that never moves the pointer MUST NOT reach readers
   through a later publication, neither in a table the later run writes nor in one it keeps.
2. MG-REQ-0902.2: before step 2, stage 6 writes its pending record
   `envs/<environment>/pending/<run_id>.json`, atomically (MG-REQ-0246), under the catalog root,
   and holds an operating-system lock on `envs/<environment>/pending/<run_id>.lock` until the
   process ends. The record is a JSON object with three members: `run_id`; `manifest_id`, the
   manifest the run builds on, or null before the first publication; and `tables`, the sorted
   physical names (`schema.table`) of every table the run will commit through the adapter. A
   successful pointer move (step 8) deletes the run's own record. A failed run leaves it in
   place. The lock file MAY stay. Readers of the catalog ignore the `pending` directory.
3. MG-REQ-0902.3: before step 2, a run takes the lock of every other record it finds. A record
   whose lock it cannot take belongs to a run still under way, and the run skips it. For each
   record whose lock it holds, it restores each listed table to its current manifest: a table
   that manifest pins is read at its pinned version (`read_at`) and written back with `replace`.
   A table that manifest does not name is not restored. These writes join the run's own commit
   in step 2, and a restored table counts as written (MG-REQ-0142.1). The run's own record lists
   both its tables and the restored ones, so a crash before its commit loses nothing to restore.
   A successful pointer move also deletes the records the run restored. A run MUST write with
   `replace` every table its current manifest does not name, so rows a failed run left in such a
   table never reach readers.
4. MG-REQ-0902.4: in 0.5 this applies to level A, the only level whose adapter Mergus writes
   in 0.5. Levels B, C and C+ apply it with their adapters (MG-REQ-0913.1). A-ext and F tables
   are not written by Mergus.

- Until: 0.10 (replaced by MG-REQ-0906, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0902_run_publishes_all_or_nothing`
- Decision: 0066, 0067

### MG-REQ-0905 · Stage-6 failures are typed

Every failure of stage 6 MUST carry its own code and an exit code of the table in
`contracts/events.md`. An exit code 10 to 19 is reserved for a broken invariant of Mergus
itself, never for an input, a resource or an outside program:

1. MG-REQ-0905.1: gold storage that cannot be opened, read or written (a catalog held by
   another process, a full disk, a DuckDB extension that cannot be loaded) fails with the
   next free `MG-09xx` code, exit code 3, retryable. The message names the gold location and
   the operation, and carries the storage's own error text.
2. MG-REQ-0905.2: a Menura command that cannot run, or whose output Mergus cannot read, fails
   with `MG-0207`. A scratch file of stage 6 that cannot be written fails as in .1.
3. MG-REQ-0905.3: before step 1, Mergus checks each candidate's column types against the
   types the gold adapter stores exactly. A type it cannot store fails with the next free
   `MG-09xx` code, exit code 1. It names the model, the column and the type. Nothing is
   tested or committed.
4. MG-REQ-0905.4: stage 6 checks the run's cancel token (MG-REQ-0708.1) before each step,
   and every connection it opens is interrupted by it. A cancelled publication ends as
   MG-REQ-0902 (from phase 0.10 MG-REQ-0906) requires, nothing reaching readers, and the run exits with code 7.
5. MG-REQ-0905.5: stage 6 reads the published manifest once, before step 1. Every table it
   keeps, the new manifest's chain and the base of the documents come from that one read.
   A publication that another writer overtakes fails at step 8 with exit code 4.

- Kind: behavior
- Verify: test `mg_req_0905_stage6_failures_are_typed`
- Depends: MG-REQ-0262, MG-REQ-0708, MG-REQ-0906
- Decision: 0201

### MG-REQ-0903 · State never lies

A published `catalog_state` MUST never describe data different from what the executor reads.
When Mergus cannot guarantee it, it MUST withdraw the evidence (omit the affected entries)
rather than publish it.

- Kind: behavior
- Verify: test `mg_req_0903_state_matches_executor_reads`

### MG-REQ-0904 · Rollback window

Gold versions referenced by a manifest inside the rollback window (default 7 days, set per
environment; from phase 0.10 the term of the store, 90 days by default, MG-REQ-0545) MUST NOT be expired.

- Kind: behavior
- Verify: test `mg_req_0904_rollback_window_kept`
- Depends: MG-REQ-0288
- Decision: 0201

### MG-REQ-0906 · Everything in one transaction, or nothing

What a run stores of intermediate and gold, with their views, their summaries and their rows of `mergus.stored`, MUST enter the store in one transaction, that is one version of the store:

1. MG-REQ-0906.1: before it, and outside it, the models are computed, their candidates tested (MG-REQ-0705), the summaries built from them (MG-REQ-0237) and the checks of Menura run on all of that (MG-REQ-0234). When something
   that blocks fails, there is no transaction: the tables of before stay whole, and raw is neither undone nor read again.
2. MG-REQ-0906.2: inside it the results, which are ready and checked, are copied, and it is committed. It computes no model and runs no test, so it is short. Any error undoes all of it.
3. MG-REQ-0906.3: what was computed well stays in the work folder, and the next run computes only what failed, what it left without computing and what changed (MG-REQ-0707).
4. MG-REQ-0906.4: the manifest and the pointer are written after the commit, from what it holds. When Mergus stops in between, the next command that writes finishes them before anything else, so that they and the store say the same.
5. MG-REQ-0906.5: a load that is committed meanwhile is neither lost nor mixed in: the models read the version of MG-REQ-0754.4.
6. MG-REQ-0906.6: it is tried with a run stopped at each point, with results larger than memory, and with the catalog in SQLite and in PostgreSQL.

- Kind: behavior
- Verify: test `mg_req_0906_publication_is_one_transaction`
- Phase: 0.10
- Depends: MG-REQ-0531, MG-REQ-0532, MG-REQ-0901
- Decision: 0201
