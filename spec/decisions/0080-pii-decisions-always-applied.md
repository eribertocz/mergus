# 0080 · PII decisions are always applied, and Mergus never cleans a value

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`security/pii.md`, MG-REQ-1031, MG-REQ-1033)

## Context
The review of #515 (issue #477) found three gaps (issue #517): a decision on the column
Mergus uses to follow a table broke resume, the watermark and delete detection; the short
form `"pseudonymize"` let a sample of the data choose the normalization, so one value could
get two pseudonyms; and a decision on a source not copied into raw was accepted and never
applied.

## Decision
- The owner ruled that Mergus never cleans or changes a value on its own: cleaning is the
  user's work. The short form hashes the value exactly as cast; a form (`text`, `email`,
  `digits`) applies only when the user writes it. Neither the detector nor the data chooses.
- The owner ruled that Mergus never accepts a decision it does not apply: what it cannot do,
  it says before it starts.
  - `block` or `pseudonymize` on a table's `key`, `incremental` or delete column is refused at
    validation. Mergus needs their real values. Power BI and Tableau let a user remove a
    column a relationship needs and fail at refresh; Mergus says so before any data moves.
  - `block` or `pseudonymize` on a source not copied into raw is refused at validation, with
    the fix to copy it. Applying them to tables read in place may come in a later phase.
- File sources take `[pii]` like database sources; MG-REQ-1031 already covers them, and an
  issue of phase 0.6 applies it.

## Consequences
- #515 refuses these cases at validation and drops the sample-based form.
- Phase 0.6 is not released, so no project depends on the old short form.
