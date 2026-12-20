# 0119 · State versions, ops migrations and released-state fixtures from 0.9

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-1541, MG-REQ-1547, MG-REQ-1548, MG-REQ-1549, `ops/upgrades.md`,
  `contracts/adapter.md`, the `close-phase` skill, roadmap phase 0.9

## Context
The audit of 2026-12-14 (decision 0112, finding AUD-12, issue #683) found that six releases
ship state while every compatibility rule sits in phase 0.11. The ops tables are created with
`CREATE TABLE IF NOT EXISTS` and no schema version, so a changed table is left with its old
shape; no manifest, pending record or ops database of a released version is ever read by a
later binary in a test; and `contracts/adapter.md` claimed a `cargo-semver-checks` protection
that runs nowhere. Each release that ships before these exist adds state that may never be
readable again.

## Decision
- The state version rule moves to 0.9 and names what the state is: manifests, pending
  records, files under `.mergus/` and the ops database (MG-REQ-1541).
- The ops schema has a version in `ops.contract` and numbered migrations applied in order in
  one transaction after a copy; creating missing tables is not a migration (MG-REQ-1547).
- From 0.9 every released version leaves a fixture of its state, read and run to a
  publication by every later version. The fixture is added after the tag by an issue the
  specifier files when closing the phase, because the release pull request changes nothing
  but the version and the changelog (MG-REQ-1711, MG-REQ-1548).
- The public API of contract crates is checked against the last tag in CI (MG-REQ-1549).
- `upgrade --check`, blue/green upgrades and the remaining upgrade rules stay in 0.11.

## Consequences
State written by 0.1 to 0.8 has no fixture and no recorded version: the first migration of
0.9 treats state without a version as version zero. Releases from 0.9 on cannot break the
state of an earlier release without a migration that a test exercises.

## Amendment 2026-12-20: where the state version lives (#825)
Contract documents have closed schemas and manifests are never overwritten, so they cannot
carry a state version. The version lives in one `state_version` file per state root (the
catalog root and `.mergus/`), in `ops.contract` and in each pending record
(MG-REQ-1541.1). A missing file means state written by 0.8 (MG-REQ-1552.1). Rejected: a
field in every contract document, because it changes four contracts and old manifests
still lack it; deriving the version from `mergus_version`, because it ties the state
version to the version of Mergus.
The command is `mergus migrate`, with its own `--rollback` because `mergus rollback` moves
an environment's pointer (MG-REQ-1553). Older state fails with `MG-1504`, newer state with
`MG-1501`. The ops database keeps its contract version as its schema version, so the ops
contract does not change (#827).
