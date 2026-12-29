---
id: model-refresh
title: Refresh modes, periods, late data and materialization
crate: mergus-plan
phase: "0.4"
status: draft
depends_on: [project-folder-config]
---

# Refresh

From phase 0.10 a model is computed whole, by `parts` or with `history`, as its declaration says (MG-REQ-0650, MG-REQ-0659). The option `refresh` is of 0.9.

| `refresh` | Behavior |
|---|---|
| `full` (default) | Rebuild the whole table |
| `incremental` | Recompute only affected periods (`partition_by`) or merge by `key` |
| `history` | Keep every version of each key (`model/history.md`) |

### MG-REQ-0651 · Full by default

A model without `refresh` MUST be rebuilt completely when its fingerprint changes.

- Until: 0.10 (replaced by MG-REQ-0600, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0651_full_refresh_default`

### MG-REQ-0652 · Incremental by period

An `incremental` model with `partition_by` MUST recompute only the periods whose input rows
changed. A change in an input without periods (for example a dimension) MUST recompute every
period:

1. MG-REQ-0652.1: a period is the half-open UTC range `[start, end)` of one grain of the
   `partition_by` column. `week` starts on Monday (ISO 8601). A `DATE` value is read as
   midnight UTC.
2. MG-REQ-0652.2: the plan touches no data (MG-REQ-0701). The caller gives the affected periods
   of each such model when it knows them. A model for which it gives none is computed whole:
   its step is written as that of a `full` model, without `incremental` and without `periods`,
   so that the plan never names a period that was not told apart.
3. MG-REQ-0652.3: the plan writes `step.incremental` `{mode: period}` and the periods it
   recomputes in `step.periods`. Periods that overlap or touch are merged, and the list is
   sorted by `start`. An empty list means nothing is recomputed.
4. MG-REQ-0652.4: until phase 0.10 a run gives no affected periods, so it computes such a model
   whole when an input changed. From phase 0.10 it gives the periods of the partition values of
   the raw rows added, changed or deleted by the loads after those that the last available
   result of the model was computed from, whether or not a run ended between them. The
   partition column is followed from the model to raw through the steps that pass it unchanged,
   which their parse tells. The model is computed whole when it has no available result, when
   the column cannot be followed, or when an input without that column changed.
5. MG-REQ-0652.5: from phase 0.10 a segment computes only the periods of its step and takes the
   others from the stored result. The table is the same, row by row, as if computed whole.
6. MG-REQ-0652.6: when such a model is computed whole, `period_start` is bound to
   `0001-01-01T00:00:00Z` and `period_end` to `9999-12-31T23:59:59.999999Z`, in SQL, in Python and
   in a preview, so that its filter keeps every row.

- Until: 0.10 (replaced by MG-REQ-0650, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0652_only_affected_periods_recomputed`
- Decision: 0152, 0163

### MG-REQ-0653 · Incremental by key

An `incremental` model with `key` and no `partition_by` MUST merge new and changed rows by
key, using the adapter's merge mode:

1. MG-REQ-0653.1: the plan writes `step.incremental` `{mode: key}` and no `step.periods`.

- Until: 0.10 (replaced by MG-REQ-0650, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0653_incremental_merge_by_key`

### MG-REQ-0654 · Incremental needs a period or a key

An `incremental` model without `partition_by` and without `key` MUST be a validation error:

1. MG-REQ-0654.1: the error is raised when the plan is built, with the next free `MG-06xx` code
   and exit code 1. With both `partition_by` and `key`, the model is by period.

- Until: 0.10 (replaced by MG-REQ-0650, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0654_incremental_needs_partition_or_key`

### MG-REQ-0655 · Lookback

With `lookback = n`, the last `n` periods MUST be recomputed on every run, in addition to the
affected ones. A recomputed period is a written period, so it gets a new token
(MG-REQ-0142.1).

1. MG-REQ-0655.1: the last `n` periods are the `n` periods of the model's `partition_by` grain
   (MG-REQ-0652.1) that end with the period containing the run's start instant. They include
   that period, even when it is not complete. The caller gives the start instant in the plan
   request, because the plan reads no clock (MG-REQ-0004). A period with no data yet is
   recomputed to nothing.
2. MG-REQ-0655.2: the plan adds these periods to `step.periods`, merged and sorted with the
   affected ones as MG-REQ-0652.3 states. The plan itself shows the lookback.
3. MG-REQ-0655.3: the tokens of recomputed periods follow MG-REQ-0142.1, which its own rule
   tests. The test of this rule checks the plan.

- Until: 0.10 (replaced by MG-REQ-0650, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0655_lookback_recomputes_without_token_noise`
- Phase: 0.5
- Depends: MG-REQ-0213
- Decision: 0065

### MG-REQ-0656 · Intermediates are computed on the fly

Intermediate models MUST NOT be stored unless `materialize = true`; materialized
intermediates live in a private internal zone, never in gold. From phase 0.9 that zone is
the schema `intermediate` of the raw store (MG-REQ-0526), and from phase 0.10 the store `intermediate` (MG-REQ-0531):

1. MG-REQ-0656.1: the plan exposes, in its Rust API, which models produce stored output. The
   plan contract carries no field for it in 1.1.0.

- Until: 0.10 (replaced by MG-REQ-0640, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0656_intermediates_not_stored_by_default`

### MG-REQ-0657 · Backfill

`mergus backfill <model> --from <date> [--to <date>]` MUST recompute the periods in the range
and publish them atomically with the rest of the run:

1. MG-REQ-0657.1: the range is widened to whole periods of the model's grain: from the start of
   the period holding `--from`, to the end of the period holding `--to`. Without `--to`, it
   ends at the end of the period holding the run's start.
2. MG-REQ-0657.2: the plan writes those periods as for MG-REQ-0652.3, whatever the changes.
   A model with no `partition_by` cannot be backfilled, which is a typed error
   with the next free `MG-06xx` code and exit code 1, raised when the plan is built.
3. MG-REQ-0657.3: a backfilled model's available result does not count, so its step is
   `compute` with reason `no_result`. Its periods are the backfill range merged with the
   affected periods the caller gives.
4. MG-REQ-0657.4: a `full` model with `partition_by` is backfilled whole: its step is `compute`
   and has no `periods`. A `history` model cannot be backfilled unless the request carries the
   rebuild confirmation of MG-REQ-0665; without it the backfill is the same typed error.

5. MG-REQ-0657.5: .2 to .4 are of 0.9. From phase 0.10 the periods are the parts of a model whose `parts` have `every` (MG-REQ-0650), all of them are computed again and nothing else, and no source is asked. Any other model
   is refused with the typed error that .2 had, one with `history` too: it is never computed again (MG-REQ-0659).

- Kind: behavior
- Verify: test `mg_req_0657_backfill_recomputes_range`
- Decision: 0201

### MG-REQ-0658 · partition_by is written in DuckDB syntax

`partition_by` MUST accept `date_trunc('<grain>', <column>)`, the DuckDB expression whose value
is the start of the period, with the grain one of `day`, `week`, `month`, `quarter` and `year`
and the column a name of MG-REQ-0305. It means the same period as `<column>:<grain>`:

1. MG-REQ-0658.1: any other expression in `partition_by` is a validation error with the next
   free `MG-06xx` code and exit code 1 that shows the accepted form. The case of `date_trunc` and
   the spaces around its parts do not matter; the grain is in lower case;
2. MG-REQ-0658.2: the form `<column>:<grain>` (MG-REQ-0366.4) is deprecated: it keeps working
   with a warning, with the next free `MG-06xx` code, that shows the new form, and
   `mergus migrate --project` rewrites it (MG-REQ-1546). `validate`, `plan`, `run` and
   `backfill` give the warning, once per occurrence, located at its line. Phase 0.10 removes it (MG-REQ-1546.1);
3. MG-REQ-0658.3: both forms give the same plan, the same periods and the same fingerprint.
   Every option, message and hint Mergus writes uses the new form, spelled
   `date_trunc('<grain>', <column>)`.

- Until: 0.10 (replaced by MG-REQ-0650, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0658_partition_by_in_duckdb_syntax`
- Phase: 0.9
- Decision: 0109
