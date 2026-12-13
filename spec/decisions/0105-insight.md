# 0105 · Status, lineage, audit at a time and alerts

- Status: accepted
- Date: 2026-12-13
- Context for: phase 0.8 (`observability/insight.md`), #591, #635, decision 0102

## Context
#635 shows that insight leaves its commands' output, options, codes, configuration and payloads
open, and that MG-REQ-1121's three states contradict the manifest `health` enum.

## Decision
- The manifest keeps `healthy`, `stale` and `degraded` (MG-REQ-0253.3), the state at
  publication. `mergus status` adds `failing`, from runs after the publication, and shows
  `stale` and `degraded` as `warning`. No contract changes for health.
- `status`, `lineage` and `audit <table> --at` read manifests and `ops` only and change
  nothing. Their `--json` are new contracts: `mergus_status`, `mergus_lineage` and
  `mergus_audit_at`, each 1.0.0. An environment that never published is `MG-1207`
  (decision 0104).
- The manifest at a time is the one the pointer named, rebuilt from publications and
  withdrawn markers; what retention removed is reported as not retained, never guessed.
- Alerts reuse what exists: the volume monitor (MG-REQ-0817) is the volume anomaly, the
  declared `fresh` the freshness breach (MG-REQ-0732), the brake of MG-REQ-0737. Abnormal
  duration mirrors the monitors: twice the median of the last 10 succeeded runs.
- The webhook is a secret reference, since its URL usually carries a token; an optional
  signing key gives an HMAC header. A failed send never changes the run (MG-REQ-0277).
- One incident per environment, kind, root and code; repeats are silent; resolution is sent
  once. Development environments never alert.
- Codes: `MG-1102` unknown lineage name, `MG-1103` no manifest at the time, `MG-1104` webhook
  send failed, `MG-1105` to `MG-1108` the incident codes of the kinds that are not errors.
- OpenTelemetry and OpenLineage move to phase 0.9 (decision 0103).

## Consequences
#591 is split by command: `status`, `lineage`, `audit --at`, alerts with incidents. MG-REQ-0183
(owner) comes before the alerts issue.
