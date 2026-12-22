# 0148 · The plan executed is made after the extraction

- Status: accepted
- Date: 2026-12-22
- Answers: defect 2 of a comment on #802 (MG-REQ-0711)

## Context

MG-REQ-0711 says that the raw tokens are part of a fingerprint. No rule said what a token is, or
when it is read, and the command line never gave one. A second `mergus run` after a change in the
source loaded the new rows into raw, skipped every model as `result_available`, published the old
rows and exited 0. It was measured with PostgreSQL, with a stored intermediate and with a CSV file.
The plan comes before the extraction, so a token read then would also miss the rows of that run.

## Decision

The token is the last load that changed a row (MG-REQ-0711.1). A run extracts, then plans once
more with the new tokens, and executes that plan (MG-REQ-0704.3). The first plan still decides
what is extracted and passes the gates, so an error is found before any source is read.

Rejected: extracting before stage 1 to 4, because an invalid project would read its sources; and
marking every model that reads raw as `compute`, because it gives up reuse and resuming.

## Consequences

- After the upgrade, every model that reads raw, directly or not, is computed once, which also
  repairs a table left with old rows. MG-REQ-1542 holds from then on.
- Until a user upgrades, changing the code of a model or removing `.mergus/work/candidates/` should
  make it compute again; the release notes of 0.9 say it once the issue has proved it.
