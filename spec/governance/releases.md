---
id: governance-releases
title: Release policy
crate: none
phase: "0.7"
status: draft
depends_on: [governance-workflow]
---

# Release policy

How versions are planned, frozen, tagged and announced. The release pull request and the
tag are in `workflow.md` (MG-REQ-1715) and `guards.md` (MG-REQ-1739).

### MG-REQ-1789 · Theme first

Each minor version (X.Y.0) MUST have one theme, planned in `roadmap.md` before work starts:
a coherent set of features that a user adopts together.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1790 · Target date

Each minor version MUST have a target date in `roadmap.md`. On that date the version ships
with what is complete, and any unfinished item moves to the next version. The date moves
only for a defect that would make the release unsafe. When everything planned for the
version is complete and tested before the date, the version MAY ship early.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1791 · Release only complete items

An item MUST ship only when it is merged, tested and documented. A single feature never
justifies a release by itself.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1792 · Accumulate on main

Between releases, finished work MUST stay on `main` unreleased. Unfinished items are never
shipped half-done.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1793 · Freeze

From one week before the target date, only fixes MAY be merged: no new feature, contract
field or rule.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1794 · Patches are for fixes only

A patch version (X.Y.Z) MUST only correct a bug, a security issue, or an engine or
dependency pin that another project needs. It never adds a feature, a contract field or a
rule. It is tagged from `main` when `main` holds no unreleased feature; otherwise the fix
ships in the next minor version.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1795 · No maintenance branches

Only the latest version MUST be supported. A fix that cannot wait for the target date is
shipped by tagging the next minor version early from `main`, which only ever holds complete
items (MG-REQ-1791, MG-REQ-1792).

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1796 · Major versions break contracts

A major version (X.0.0) MUST be the only place for breaking changes, announced in
`roadmap.md` at least one minor version ahead, with the replaced behavior deprecated in the
meantime.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1797 · Cross-project needs

A request from another project MUST go into the next planned release of its kind (patch or
minor), not into a release of its own, unless it blocks that project's production use.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1798 · Release notes

Every release MUST publish notes written for its users: what was added, changed, fixed and
deprecated, with the contract versions it produces and accepts.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1799 · Plan, then tag

Before tagging, the `roadmap.md` row of the version MUST list exactly what shipped; anything
moved out is listed in a later row, never dropped.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101
