# 0178 · The bound of a load stays in raw

- Status: accepted
- Date: 2026-12-26
- Amends: 0173
- Rules: MG-REQ-0465

## Context
MG-REQ-0465 put the bound of a load in the raw catalog and removed it in the commit of its `ops.loads` row.
Raw and ops are two catalogs, and no commit covers both (#935). A commit of its own for each bound would
also make a run with no change cost more the more tables there are.

## Decision
The bound is written with the first rows of its load, in one commit. It is never removed by its own load: the
next load of the table replaces it. A bound whose load has an `ops.loads` row is finished and ignored, so a
crash at any point leaves nothing wrong. It is read in a statement of its own just before the first chunk:
it can only be older than what the chunk reads, which loses nothing.

## Alternatives
- Removing it in a second commit to raw: one more commit for each load, and the same reading after a crash.
- Keeping it in ops: the first rows would be in raw without their bound.
- One transaction in the source for the bound and the first chunk: it stays open while the chunk is read.

## Consequences
One small row for each incremental table stays in raw. For MG-REQ-0527, two machines that begin at once meet
in that row: the second commit fails whole, before a row of it is written.
