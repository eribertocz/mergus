# mergus-quality

Tests, contracts, monitors, gate decisions.

## What it does

- Parses each `checks` entry of a model, from the effective options `mergus-project` reads,
  as `[block|warn] <test>(<arguments>)` with the tests of `quality/tests.md`
  (MG-REQ-0801): `not_null`, `unique`, `accepted_values`, `range`, `relationship`, `expr`,
  `row_count_change` and `freshness`. No prefix means `block`.
- Refuses an unknown test (`MG-0801`) and a malformed entry (`MG-0802`), each with the
  closest test, and an entry that uses a clock or random function such as `current_date` or
  `now()` (`MG-0803`): tests use run parameters such as `$run_date` (MG-REQ-0804).
- Compiles all the tests of a table into one query that reads the table once and returns one
  `BIGINT` count of violations per test (MG-REQ-0812). Values are bound parameters.
- For an incremental model, counts row-level violations only in the changed periods, while
  `unique` and `relationship` compare the new rows with the existing ones (MG-REQ-0814).

## What it does not

- It does not run the query: the runtime runs it, with the values of `QualityQuery::bind`.
- It does not decide whether a version is published, nor write test messages: that is the
  stage-6 gate of a later issue.
- It has no `quarantine` action; that comes after the MVP.
- It has no contracts or monitors yet.
