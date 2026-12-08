# 0084 · How a column that looks personal is held

- Status: accepted
- Date: 2026-12-08
- Rules: MG-REQ-0406, MG-REQ-1031.2
- Issue: #540

## Context

MG-REQ-0406 held a new column that looks personal with "an incident", but gave it no code, no
exit code and no text, and said the column "MUST NOT be read" while MG-REQ-1032 checks a
sample of its values. MG-REQ-1031.2 said "every column on every extraction", MG-REQ-0406 "a
column that appears after the first extraction". Issue #540.

## Decision

- Which columns: on every extraction, a column raw does not have yet (all columns at a table's
  first load) and that has no `[pii]` decision. Nothing is stored: a held column is checked
  again until it is classified, and a column already in raw is never held, so a run never
  starts holding a column it loaded before.
- The name is checked first, and a column its name flags is never read. Otherwise the sample of
  MG-REQ-1032, already approved as "a small in-memory sample never stored", is the first 100
  non-null values among the rows the extraction reads, in its order, so it is deterministic.
  A column the sample flags is removed from every batch before anything is written: it never
  reaches raw. "Not read" becomes "does not reach raw", which is what protects the data.
- The incident is a warning with its own `MG-10xx` code that does not change the exit code,
  as the owner ruled for clashing names (decision 0079): a slip that must not stop the run, said
  plainly in the report. It lists the four `[pii]` lines to copy.
- The notice of a column that passes is a report line, not at a table's first load, where
  every column is new.
- Database and file sources alike, as `[pii]` applies to both (MG-REQ-1031).
- A flagged key, incremental or deletes column cannot be held: the table cannot load without
  it, and `block` or `pseudonymize` cannot apply to it (MG-REQ-1031.4). That table stops with
  an error that names the column and the two decisions it takes, `allow` or `none`; the other
  tables load. Found by #545.

## Consequences

A source that adds an `email` column keeps loading; raw lacks the column and the report says
how to classify it. Nothing about held columns is kept between runs.
