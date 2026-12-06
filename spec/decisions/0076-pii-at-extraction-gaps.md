# 0076 · PII at extraction: missing columns stop one table, labels are not stored

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`security/pii.md` MG-REQ-1031), #502, #477

## Context
The implementer of #477 found three gaps in MG-REQ-1031 (#502): what a `[pii]` key naming a
missing column stops, where raw keeps the labels `pii` and `pseudonymized`, and how a flagged
column is held while MG-REQ-0406 is implemented by a later issue (#478).

## Decision
- A `[pii]` key naming no declared table fails validation before any source is read. A key
  naming a column the table does not have when it is read stops that table only, like a
  breaking change (MG-REQ-0407), and the other tables of the source load. The owner chose
  this over stopping the whole source. A column that was loaded before and is now missing is
  the "dropped or renamed" case of MG-REQ-0407.2.
- Labels are not stored in raw. They follow from the source's `[pii]` decisions of the run,
  which lineage (MG-REQ-1035) and the manifest (MG-REQ-1037) read.
- Holding (MG-REQ-1031.2) is implemented with MG-REQ-0406 in #478; #477 implements the
  decided columns.

## Consequences
- Two new error codes, `MG-1004` (unknown table) and `MG-1005` (missing column), the next
  free ones of `MG-10xx`.
- No per-column metadata in raw, and nothing in `ops`.
- Rejected: stopping the whole source for one missing column, because the other tables are
  correct; a DuckLake column comment or an `ops` table for labels, because the decisions
  already state them and a stored copy could disagree with them.
