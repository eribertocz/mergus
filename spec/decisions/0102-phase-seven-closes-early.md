# 0102 · Phase 0.7 closes with what is complete

- Status: accepted
- Date: 2026-12-13
- Context for: phase 0.7 (`observability/insight.md`, MG-REQ-0183, MG-REQ-1307,
  MG-REQ-1314 to MG-REQ-1317, roadmap), #591, #592, #594, #635

## Context
Spec-defect #635 shows that insight (MG-REQ-1121 to MG-REQ-1127) leaves its commands'
output, options, codes, configuration keys and payloads open, and that MG-REQ-1121's states
contradict the manifest `health` enum (MG-REQ-0253.3). Answering it is a design of three
commands, a webhook, two exporters and a contract change. It also leans on phase 0.8:
freshness breach (MG-REQ-0732) feeds health and alerts. The rules of #592 lean on later
phases too: MG-REQ-1307 confirms `promote` and `rollback` (decision 0099), MG-REQ-1317 shows
the diff of MG-REQ-1228 (phase 0.8), and MG-REQ-1314 and MG-REQ-1315 extend MG-REQ-1312
(phase 1.1) and show health and lineage. MG-REQ-0183 shows the owner on incidents, which
MG-REQ-1125 opens. The freeze of 0.7 is 2026-12-16 (MG-REQ-1793), and only complete items
ship (MG-REQ-1791).

## Decision
`observability/insight.md`, MG-REQ-0183, MG-REQ-1307 and MG-REQ-1314 to MG-REQ-1317 move to
phase 0.8. Their text does not change; #635 is answered there before #591 is launched, split
by command. #591, #592 and #594 move to milestone 0.8. Every other behavior rule of phase 0.7
is implemented and its process rules hold by review and check, so 0.7 is complete and may
ship before its target date (MG-REQ-1790).

## Consequences
Phase 0.7 ships the run journal and `ops` tables, the run report and its actor, quality
metrics and profiles, the audit log and `audit verify`, environments, withdrawn manifests,
DuckLake locations in manifests and forced schema changes. `status`, `lineage` and
`audit <table> --at` come with phase 0.8.
