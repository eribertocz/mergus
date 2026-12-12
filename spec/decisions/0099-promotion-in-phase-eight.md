# 0099 · Promotion moves to phase 0.8

- Status: accepted
- Date: 2026-12-12
- Context for: phase 0.7 (`environments/promotion.md`, roadmap), #588, #630

## Context
`diff`, `promote` and `rollback` (MG-REQ-1221 to MG-REQ-1227) leave their output, error
codes, git reading and manifest members open (#630). Their parts also lean on what decision
0093 put in phase 0.8: change classification (MG-REQ-1204) for `diff`, publication of a run
that mixes reused and computed tables (MG-REQ-1203.5, `MG-1205`) for a promotion after prod
advanced, and scheduling for MG-REQ-1227.

## Decision
The whole of `environments/promotion.md` moves to phase 0.8, next to the rest of
environments and scheduling. Its text does not change; #630 is answered there before #588 is
launched. #588 moves to milestone 0.8.

## Consequences
Phase 0.7 ships environments with their physical tables, write guard and reuse from prod,
without `diff`, `promote` and `rollback`.
