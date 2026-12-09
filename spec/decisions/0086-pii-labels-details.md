# 0086 · Details of PII labels, the gold gate and the manifest

- Status: accepted
- Date: 2026-12-09
- Context for: MG-REQ-1035, MG-REQ-1036, MG-REQ-1037, MG-REQ-0720; answers #551

## Context
Issue #479 could not start: the gold gate had no error code, the model `pii` option had no
codes or scope, the manifest had no member for labels, and nothing said how labels reach stage 6.

## Decision
- The gold gate is error `MG-1010` of the PII gate of stage 4, which is checked from 0.6 on.
- The `pii` option lives only in the model's own options; each entry holds one of `none` or
  `allow` and a non-empty reason. `MG-1011` is a malformed entry, `MG-1012` an unknown column,
  both raised when the plan is built.
- Each manifest table gains an optional `pii` array of {`column`, `labels`}, sorted, only
  labelled columns (an array, since the contract schemas have no open object; #565); manifest `1.1.0`.
- Labels are recomputed where they are needed from the project and the plan's lineage; no
  contract carries them, so `mergus_plan` does not change.

## Consequences
- Issue #479 gains `crates/mergus-cli/` (stage 4 and the error pages) and `schemas/`.
- Folder options do not change.

## Addendum (answers #560)
Output columns are fully known only in stage 5. Before it, a model's columns are those its parse
names (MG-REQ-1035.7). A Python model or an opaque SQL model gets the unknown-column check
(`MG-1012`) and the gold gate (`MG-1010`) in step 1 of stage 6, with its real columns, before any
commit (MG-REQ-1036.2). Computing schemas in stage 4 was rejected: it moves catalog reads and
schema work before the gates. Blocking an opaque gold model as a whole was rejected: it breaks
"one error per column".
