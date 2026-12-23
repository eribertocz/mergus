# 0163 · What the audit of 0.9 changed

- Status: accepted
- Date: 2026-12-23
- Context for: MG-REQ-0211, 0216, 0604, 0605, 0652, 0707, 0717, 0803, 1122, 0716, 1355

## Context
Before 0.9, a review tried common projects with the real binary. Most defects were code that did not
follow its rule. These came from a rule that said nothing or said the wrong thing:
- a second run without changes failed, because the catalog document was built otherwise for a table
  that was not computed again, at the same snapshot;
- `sum` of an integer could not run, and time zones needed an extension that was not in the binary;
- `run b` failed when `a` had no result at hand;
- an incremental model computed whole had an empty period;
- the tests of an intermediate model were read and never run;
- each load read the whole load registry again, `plan` was quadratic in the depth of the graph,
  `validate` cubic in the gold tables with `fresh`, and parallel steps shared no memory limit.

## Decision
- `sum` of an integer is `DECIMAL(38,0)`: exact, and known by Parquet, Polars and every BI tool.
  `BIGINT` would fail for large sums; a `DOUBLE` would round.
- `icu` comes with the crate (`bundled-icu`), as decision 0036 already assumed: the same result on each
  machine, with no network.
- A run never reads a stale input. A missing intermediate is computed, because nobody else sees it. A
  published table is not changed by a selection that did not name it, so the run stops and gives the
  exact selector. The alternative, computing from the old result, would keep it under the fingerprint
  of the new one.
- A selection keeps the results of the other models. Deleting them made the next run do it all again.
- A test the user wrote always runs. The alternative, refusing `checks` outside gold, would let a bad
  intermediate be found only by its effect.
- The growth of the work is a rule tested by counting, because a time on a small test project shows
  nothing. The full governor stays in 0.12; an equal share needs no forecast.

## Consequences
The binary grows by the size of `icu`. A project whose intermediate models have failing tests
stops publishing with 0.9: the release notes say so.
