---
id: quality-evaluation
title: How tests run, monitors, profiles and how quality travels
crate: mergus-quality
phase: "0.5"
status: draft
depends_on: [quality-tests]
---

# Evaluation

### MG-REQ-0811 · Before publication

Tests MUST run in stage 6 on candidates, before the adapter commit, so that a failing version
is never visible.

- Kind: behavior
- Verify: test `mg_req_0811_tests_before_commit`

### MG-REQ-0812 · One pass per table

All tests of a table MUST be compiled into one query that reads the data once and counts the
violations of each test:

1. MG-REQ-0812.1: the result has one row. For the `n`-th test of the model's effective
   `checks` (MG-REQ-0333), counted from 1 whatever its prefix, it has a `BIGINT` column
   `check_<n>` holding the test's violations, and it has a `BIGINT` column `checked_rows`,
   the number of rows the row-level tests read (MG-REQ-0814).
2. MG-REQ-0812.2: violations are counted as:
   - `not_null`: rows with a null in any column its patterns name;
   - `unique`: rows with no null in the columns whose values appear in more than one row;
   - `accepted_values`: rows whose value is not null and not in the list;
   - `range`: rows whose value is not null and lower than `min` or greater than `max`;
   - `relationship`: rows whose value is not null and absent from the other model's column;
   - `expr`: rows for which the condition is false or null;
   - `row_count_change`: 1 when `|n - p| * 100 > max * p`, `n` being the new row count and
     `p` the `row_count` of the table's entry in the manifest that the environment's pointer
     names (MG-REQ-0253); 0 when there is no such entry or its `row_count` is null;
   - `freshness`: 1 when the newest non-null value of the column is older than `$run_time`
     minus the duration, or when the column has no non-null value; otherwise 0. A `DATE`
     value is read as midnight UTC.
3. MG-REQ-0812.3: every literal, bound, `p`, `$run_date`, `$run_time` and changed period is a
   bound parameter (MG-REQ-0007).

From phase 0.10 the tests are those of MG-REQ-0808, whose violations are the bad rows of Pauta.

They read the whole table, in as few passes as they allow.

- Kind: behavior
- Verify: test `mg_req_0812_single_pass_per_table`
- Depends: MG-REQ-0007, MG-REQ-0253, MG-REQ-0333, MG-REQ-0801, MG-REQ-0804
- Decision: 0201

### MG-REQ-0813 · Metrics even when blocked

Test results and counts MUST be stored in `ops.quality` even when the publication is blocked:

1. MG-REQ-0813.1: every `quality_result` event of the run gives one `ops.quality` row of kind
   `test`, or `integrity` for the Menura integrity checks of MG-REQ-0805, with its
   `failing_rows`, through a `quality` journal line (MG-REQ-1102.2);
2. MG-REQ-0813.2: the rows are journaled before the publication gate decides, so a blocked or
   failed run keeps them;
3. MG-REQ-0813.3: `run` and `backfill` emit one `quality_result` event per test, with `model`,
   `test` (the entry of `checks` as written), `status` (`passed`, `warned` or `failed`) and
   `failing_rows`; one per Menura integrity check, with `model` the check's target and `test`
   its `check_id`; and one per monitor (MG-REQ-0817.1). Each is journaled first
   (MG-REQ-1102.2), in the order the checks end, and all of them come before `published`
   and before the diagnostic of a blocked publication;
4. MG-REQ-0813.4: a test or integrity row copies `failing_rows` from its event and has a null
   `measured`.

- Kind: behavior
- Verify: test `mg_req_0813_metrics_stored_when_blocked`
- Phase: 0.7
- Depends: MG-REQ-1102
- Decision: 0057, 0091

### MG-REQ-0814 · Incremental evaluation

For incremental models, row-level tests MUST evaluate only changed periods; `unique` and
`relationship` MUST compare new rows with existing ones:

1. MG-REQ-0814.1: the row-level tests are `not_null`, `unique`, `accepted_values`, `range`,
   `relationship` and `expr`. `row_count_change` and `freshness` always read the whole
   candidate table.
2. MG-REQ-0814.2: for a model by period, the changed periods are the `step.periods` of the
   plan (MG-REQ-0652.3), each the half-open range `[start, end)` of the `partition_by` column,
   bound as parameters. A row-level test counts only the rows inside one of them; with no
   period it counts none. A model by key (MG-REQ-0653) or not incremental is tested whole.
3. MG-REQ-0814.3: `unique` counts the rows inside the changed periods whose values appear in
   more than one row of the whole candidate table.
4. MG-REQ-0814.4: `relationship` looks a value up in the whole other model: its candidate when
   the run builds it, otherwise its published version.

- Until: 0.10 (replaced by MG-REQ-0808, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0814_incremental_tests_on_changed_periods`
- Depends: MG-REQ-0652, MG-REQ-0653, MG-REQ-0812

### MG-REQ-0815 · Failing rows sample

Up to a configurable number of failing rows per test (default 100) MUST be stored in the ops
zone (from phase 0.10 in the work folder), never in gold, with `pii` columns pseudonymized:

1. MG-REQ-0815.1: the number is `project.toml` `[ops]` `failing_rows_sample`, an integer from 0
   to 10000, default 100; 0 stores no sample. From phase 0.10 the key is of
   `[operations]`, and the samples are in the work folder, never in operations (MG-REQ-0536.3);
2. MG-REQ-0815.2: every test whose `failing_rows` counts rows samples them (from phase 0.10 `required`, `key` and every check but `rows`; until then those that follow): `not_null`,
   `unique`, `accepted_values`, `range`, `relationship` and `expr`. `row_count_change`,
   `freshness` and the monitors judge the whole table and store no sample;
3. MG-REQ-0815.3: a sampled row is one `ops.failing_rows` row: `row_number` from 1, and `row` a
   JSON object with one member per column of the model, sorted by name, each value as DuckDB
   casts it to `VARCHAR` (null stays null). The sample is the first rows in the order of the
   model's key, or of all its columns when it has no key;
4. MG-REQ-0815.4: a column labelled `pii` holds the pseudonym of MG-REQ-1033 (`mergus-security`,
   the environment key, no normal form) instead of its value; a column labelled
   `pseudonymized` already holds one and is copied.

- Kind: behavior
- Verify: test `mg_req_0815_failing_rows_sampled_in_ops`
- Phase: 0.7
- Depends: MG-REQ-1102
- Decision: 0057, 0091, 0201

### MG-REQ-0816 · Errors that explain

A blocking failure MUST print the test, the model, failing and total row counts, up to three
example keys, and which published version stays visible.

1. MG-REQ-0816.1: the example keys are the values, in the failing rows, of the columns of the
   model's `key` option (MG-REQ-0653); with no `key`, of the columns of the model's first
   `unique` test; with neither, the message prints no example key and says that the model has
   no key. Example keys are printed, never stored, and from phase 0.10 personal ones are hidden
   (MG-REQ-1069).
2. MG-REQ-0816.2: for a test that counts rows (MG-REQ-0815.2) the failing count is its violations and
   the total is `checked_rows` (MG-REQ-0812.1).
3. MG-REQ-0816.3: `row_count_change` and `freshness` judge the whole table: their message
   prints no row counts and no example keys, and says that the test judges the whole table.
4. MG-REQ-0816.4: from phase 0.10 the columns of .1 are those of `key`, and `rows` is judged as in .3.

- Kind: behavior
- Verify: test `mg_req_0816_failure_message_contents`
- Depends: MG-REQ-0653, MG-REQ-0812, MG-REQ-0814
- Decision: 0201

### MG-REQ-0817 · Automatic monitors

Every published table MUST get, without configuration, a volume monitor and a freshness
monitor based on run history, acting as `warn`:

1. MG-REQ-0817.1: both run on every gold table the run publishes, after its tests. Each gives a
   `quality_result` event (`test` `volume` or `freshness`, `failing_rows` 1 when `warned`, else
   0) and an `ops.quality` row of kind `monitor` with the same `failing_rows` and whose
   `measured` is its value;
2. MG-REQ-0817.2: the volume monitor measures the table's row count. Its history is the
   `measured` of the table's last 10 `volume` rows in `ops.quality`, whatever their status. It
   is `warned` when the count is below half or above twice the median of the history;
3. MG-REQ-0817.3: the freshness monitor measures the seconds from the table's previous
   publication, the `started_at` of the last run whose `ops.runs.manifest_id` is not null and
   that has a `volume` row for the table, to the `started_at` of this run. Its history is the
   non-null `measured` of the table's last 10 `freshness` rows. It is `warned` when the value
   is above twice the median of the history. With no previous publication, `measured` is null
   and the monitor is `skipped`;
4. MG-REQ-0817.4: "last 10" orders rows by the `started_at` of their run, newest first, then
   by `recorded_at`. With fewer than 3 values of history, a monitor is `skipped`; otherwise it
   is `passed` or `warned`. A monitor never blocks, and in phase 0.7 it does not change the
   quality counts or status of the manifest (MG-REQ-0819).

- Kind: behavior
- Verify: test `mg_req_0817_volume_and_freshness_monitors`
- Phase: 0.7
- Depends: MG-REQ-1102
- Decision: 0057, 0091

### MG-REQ-0818 · Column profile

In the same pass, Mergus MUST compute per column: null ratio, approximate distinct count,
minimum and maximum, stored in `ops.profiles`:

1. MG-REQ-0818.1: the profile covers every column of every gold table the run computes, over
   the rows the tests read (MG-REQ-0814): `scope` is `periods` when the tests read only the
   periods the run computed, and `full` otherwise. From phase 0.10 it
   is always `full`;
2. MG-REQ-0818.2: `distinct_count` is DuckDB's `approx_count_distinct`; `null_ratio` is
   `null_count / row_count`, 0 for an empty table;
3. MG-REQ-0818.3: `min_value` and `max_value` are DuckDB's `min` and `max` cast to `VARCHAR`
   for numeric, boolean, text, date, time and timestamp columns; they are null for any other
   type, for an all-null column, and for a column labelled `pii` or `pseudonymized`.

- Kind: behavior
- Verify: test `mg_req_0818_profile_in_same_pass`
- Phase: 0.7
- Depends: MG-REQ-1102
- Decision: 0057, 0091, 0201

### MG-REQ-0819 · Quality travels with the data

The manifest MUST carry, per table, passed tests and active warnings. A warning MUST propagate
through lineage to downstream gold tables and MUST clear when a later run passes.

1. MG-REQ-0819.1: a gold table is warned when one of its own tests warned, or when a gold table
   upstream of it in lineage is warned in the manifest being written. Upstream is transitive,
   through models of any layer. Its `quality.status` is then `warned`. `passed`, `warned` and
   `failed` stay the counts of its own tests (MG-REQ-0253.3), so `warned` can be 0 when the
   warning comes only from upstream.
2. MG-REQ-0819.2: a table the run does not recompute keeps its own counts from the previous
   manifest. Its propagated warning is recomputed on every run from the current statuses of its
   upstream gold tables. A warning clears once the table's own tests and every upstream gold
   table pass.

- Kind: behavior
- Verify: test `mg_req_0819_warning_propagates_and_clears`
