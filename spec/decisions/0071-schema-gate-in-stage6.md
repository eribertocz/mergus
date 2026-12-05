# 0071 · The schema gate runs in stage 6

- Status: accepted
- Date: 2026-12-05
- Context for: phase 0.5 (`run/gates.md` MG-REQ-0720.2, `publish/sequence.md` MG-REQ-0901), #447

## Context
MG-REQ-0720 ran every gate in stage 4. The schema gate (MG-REQ-0232) compares the candidate
`catalog_schema` with the published one. That schema lists the storage types of every gold
relation, and before stage 5 no gold model has been computed. On a first run, its inputs do
not exist yet either (#447).

## Decision
The schema gate runs in stage 6, step 1, after the tests of the candidates and before
step 2 commits anything. It reads the schema described from the candidates in work. Stage 4
reports it as checked in stage 6.

## Consequences
- A blocked schema gate still commits nothing and ends with exit code 5, as MG-REQ-0232
  requires. The work spent in stage 5 is lost. That is the price of checking real types.
- Stage 6 describes the candidates, not the gold tables after commit, to build the
  `catalog_schema`.
- Rejected: deriving types in stage 4 by describing each gold model's SQL against empty
  inputs. Types of inputs not yet extracted are unknown, and the result could differ from
  what stage 5 computes.
