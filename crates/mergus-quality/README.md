# mergus-quality

Tests, contracts, monitors, gate decisions.

## What it does

- Reads the tests of a model from the effective options `mergus-project` reads: each item of
  the tables `[<model>.checks]`, which block, and `[<model>.warnings]`, which warn
  (MG-REQ-0806). `not_null`, `unique`, `accepted_values`, `relationship`, `freshness` and
  `row_count_change` are the tests of those names, and each `expect` is a SQL condition. A
  `not_null` pattern is a DuckDB `GLOB`, matched without case (`matches_column`).
- Parses each entry of the deprecated list form of `checks`
  as `[block|warn] <test>(<arguments>)` with the tests of `quality/tests.md`
  (MG-REQ-0801): `not_null`, `unique`, `accepted_values`, `range`, `relationship`, `expr`,
  `row_count_change` and `freshness`. No prefix means `block`. Columns are bare names
  `[A-Za-z_][A-Za-z0-9_]*`; `not_null` patterns add `*`.
- Checks the tests of the whole project when it is validated, and gives the sorted texts of
  each model's tests its fingerprint takes, the same for both forms (`model_tests`).
- Writes a list as the tables that replace it (`rewrite_checks`), for the warning of the
  deprecated form and `mergus migrate --project`.
- Refuses an unknown test (`MG-0801`, with the closest test) and a malformed entry
  (`MG-0802`, with the closest test and what is wrong), including a `relationship` to a model
  the project does not define.
- Checks the SQL of `expect` and `expr` on the tree the `SqlParser` port gives for `SELECT <text>`
  (MG-REQ-0193): it must parse as one expression, use no parameter but `$run_date` and
  `$run_time`, and call no clock or random function such as `current_date` or `now()`
  (`MG-0803`, MG-REQ-0804). A string literal never matches.
- Refuses an `expr` that reads outside the row it tests (`MG-0806`, MG-REQ-0807): a
  subquery, a table function, a table reference, or a call of `getenv`, `nextval`,
  `currval`, `setseed`, `current_setting` or `getvariable`. The error names the construct.
- Compiles all the tests of a table into one query that reads the table once and returns one
  `BIGINT` count of violations per test, `check_<n>`, then `checked_rows` (MG-REQ-0812).
  Every literal, bound, published row count, `$run_date`, `$run_time` and period is bound.
- For an incremental model by period, counts row-level violations only in the changed
  periods; `unique` compares them with the whole candidate table, and `relationship` with the
  whole referenced model (MG-REQ-0814).
- Decides step 1 of stage 6 on the result of every test (MG-REQ-0803): a failing test
  without prefix or with `block` blocks the whole run with `MG-0804`; a failing `warn` test
  only warns, and the table's tally counts it. The message of a blocked run names each
  failing test, its model, its failing and total rows, up to three example keys and the
  manifest that stays visible (MG-REQ-0816). The keys are the columns of the model's `key`,
  else of its first `unique` test (`example_columns`); with neither, the message says the
  model has no key. `row_count_change` and `freshness` print no counts: they judge the whole
  table. `compile_examples` builds the query of the keys, ordered by the key.
- Finds the tables a warning reaches (`propagate`): the warned tables and every table
  downstream of one through lineage of any layer, never upstream (MG-REQ-0819.1). The runtime
  sets `quality.status = warned` on the gold tables it reaches.

## What it does not

- It does not run the query: the runtime runs it, with the values of `QualityQuery::bind`,
  the run's start time read once per run and the published row count of the manifest.
- It does not store results in `ops.quality` or sample failing rows.
- It has no `quarantine` action; that comes after the MVP.
- It has no contracts or monitors yet.
