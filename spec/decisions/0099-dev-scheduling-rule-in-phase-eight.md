# 0099 · MG-REQ-1227 moves to phase 0.8 with scheduling

- Status: accepted
- Date: 2026-12-12
- Context for: phase 0.7 (`environments/promotion.md`), #588

## Context
MG-REQ-1227 says that `dev-*` environments run only on demand. Scheduling (#589, #590) and
`dev-*` environments (MG-REQ-1204 to MG-REQ-1208) moved to phase 0.8 (decision 0093), so in
phase 0.7 there is no schedule to refuse and no `dev-*` environment to test.

## Decision
MG-REQ-1227 moves to phase 0.8, next to scheduling. Its text does not change. #588 no longer
lists it, nor MG-REQ-1228, which decision 0093 already moved.

## Consequences
Phase 0.7 promotion covers MG-REQ-1221 to MG-REQ-1226.
