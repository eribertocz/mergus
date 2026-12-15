# 0126 · One rule and the first free code for an environment that never published

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-1229, MG-REQ-1209.1, MG-REQ-1121.1, the introduction of
  `environments/promotion.md`, issue #717

## Context
`mergus status`, `diff`, `promote` and `rollback` stop with `MG-1207` when an environment never
published, but no rule defined that error: it lived in an introduction, so its catalog entry
had no rule to list (MG-REQ-1335.3). `MG-1206` belonged to MG-REQ-1209.1, which a later issue
implements, so the first issue to emit `MG-1207` left a gap (MG-REQ-1335.6).

## Decision
- MG-REQ-1229 defines the error once, for every command that reads an environment's current
  manifest, as `MG-1206`.
- The commit conflict of MG-REQ-1209.1 becomes `MG-1207`. Neither code was ever released.
- The issue of MG-REQ-1209 depends on the issue of MG-REQ-1121, which adds `MG-1206`.

## Consequences
Codes are added in the order the issues merge, without gaps.
