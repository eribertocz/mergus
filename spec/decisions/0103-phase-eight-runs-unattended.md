# 0103 · Phase 0.8 runs unattended; Reach moves to 0.9; the UI is one phase

- Status: accepted
- Date: 2026-12-13
- Context for: roadmap phases 0.8 to 0.10, MG-REQ-1789, MG-REQ-1790, MG-REQ-1799, #644

## Context
After decisions 0099 and 0102 the 0.8 row held about 70 rules in unrelated themes: new
sources and authoring tools, documentation and the MCP adapter, scheduling, promotion and
insight. A minor version has one theme a user adopts together (MG-REQ-1789) and a target date
(MG-REQ-1790). Scheduling, promotion and insight lean on each other: freshness (MG-REQ-0732)
feeds health and alerts, promotion needs change classification (MG-REQ-1204) and scheduling
(MG-REQ-1227). The new sources and tools lean on none of them. Phase 0.11 is referenced by code
and tests, so it keeps its number.

## Decision
- Phase 0.8, "Run unattended": run/scheduling, change classification (MG-REQ-1204),
  promotion, insight, model owners, `run status` (MG-REQ-1316) and confirmations
  (MG-REQ-1307). Target date 2027-01-06, freeze
  2026-12-30.
- Phase 0.9, "Reach": extract/rest, project/tools, governance/docs, the MCP adapter
  (MG-REQ-0290 to MG-REQ-0294), ADBC drivers (MG-REQ-0197), MySQL and SQLite (MG-REQ-0196.4),
  locked output (MG-REQ-0802), `init --from` (MG-REQ-1303), `dev` (MG-REQ-1308), completions
  (MG-REQ-1311), and the developer's environments: dev sample (MG-REQ-1205), cleanup
  (MG-REQ-1207), branch environments (MG-REQ-1208), their `diff` (MG-REQ-1228) and `review`
  (MG-REQ-1317), which lean on `dev`. OpenTelemetry (MG-REQ-1126) and OpenLineage (MG-REQ-1127) export to
  other tools, so they join Reach. Its date is set when 0.8 ships.
- `describe --json` (MG-REQ-1312), its state (MG-REQ-1314) and `profile` (MG-REQ-1315) show
  only what the current identity may see, so they move to phase 0.11 with the identities
  (`security/identities.md`): Mergus 1.0 ships them.
- Phase 0.10, "The UI": ui/integration joins ui/experience; the former phase 0.9 is removed.
- The 0.7 row names DuckLake locations in manifests (decision 0100), which 0.7.0 ships.
Rule texts do not change; only phases move.

## Consequences
The 0.8 issues cover scheduling, environments, promotion and insight only. The UI and its
host dependencies are due by phase 0.10.
