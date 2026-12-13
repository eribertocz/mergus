# 0101 · Release policy

- Status: accepted
- Date: 2026-12-13
- Context for: `governance/releases.md`, `roadmap.md`

## Context
Releases so far followed phases with no target date, and a request from another project
(Accipiter, #629) raised the question of releasing a single feature on its own. The owner
set a release policy.

## Decision
The owner's release policy becomes MG-REQ-1789 to MG-REQ-1799: one theme and one target
date per minor version, only complete items ship, a freeze one week before the date,
patches for fixes only, no maintenance branches, breaking changes only in a major version,
cross-project requests in the next planned release, user-facing release notes, and a
roadmap row that lists exactly what shipped.

## Consequences
`roadmap.md` needs a target date per minor version; the specifier proposes the dates and
the owner confirms them. Phase 0.7 is the first version planned this way.
