---
id: ops-upgrades
title: State migrations, upgrade checks and deprecation
crate: mergus-runtime
phase: "0.11"
status: draft
depends_on: [ops-recovery]
---

# Upgrades

### MG-REQ-1541 · State version is separate

The state format MUST have its own version, separate from the version of Mergus:

1. MG-REQ-1541.1: the state is the manifests, the pending records, the files under
   `.mergus/` and the ops database. The state version that wrote them is carried by: a file
   `state_version` holding `{"state_version": <positive integer>}` at the catalog root and
   in `.mergus/`; the ops database's `ops.contract` (MG-REQ-1547); and a member
   `state_version` of each pending record. Contract documents (manifests, the `latest`
   pointer, run reports, journal lines) carry no state version: their `contract_version`
   versions them;
2. MG-REQ-1541.2: a binary that finds state of an older version MUST require
   `mergus migrate`, which backs up first and supports `rollback`;
3. MG-REQ-1541.3: a binary older than the state MUST refuse to run with the error `MG-1501`,
   exit with code 1 and name both versions.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1541_state_version_checked`
- Decision: 0119

### MG-REQ-1542 · Upgrading does not recompute everything

Fingerprints MUST NOT include the Mergus version, only content and calculation rules, so
that upgrading does not rebuild unchanged models.

- Kind: behavior
- Verify: test `mg_req_1542_upgrade_keeps_fingerprints`

### MG-REQ-1543 · upgrade --check

`mergus upgrade --check` MUST run the new version on a sample and compare results with prod,
reporting how many models change.

- Kind: behavior
- Verify: test `mg_req_1543_upgrade_check_compares`

### MG-REQ-1544 · Blue/green upgrade

`mergus upgrade --env <name>` MUST build with the new version in a separate environment that
is then compared and promoted like any change; prod never stops.

- Kind: behavior
- Verify: test `mg_req_1544_blue_green_upgrade`

### MG-REQ-1545 · Pinned engines

Each Mergus version MUST pin exact DuckDB and Polars versions; changing them is a new Mergus
version with behavior-change notes. From phase 0.9 it also pins the Python and `uv` versions
of MG-REQ-0681, and each minor version pins the latest stable release of each on its freeze
date (MG-REQ-1793).

- Kind: process
- Verify: check `pinned-engines`
- Decision: 0106

### MG-REQ-1546 · Deprecation policy

A deprecated option MUST keep working, with a warning that names its replacement, until the
next major version, which is the only version that may remove it (MG-REQ-1796); and
`mergus migrate --project` MUST rewrite it to its replacement.

- Kind: process
- Verify: review `deprecation-policy`

### MG-REQ-1547 · The ops schema has ordered migrations

The ops database MUST carry its schema version in `ops.contract` (MG-REQ-0278.2):

1. MG-REQ-1547.1: each change to an ops table is a numbered migration; a binary that opens an
   ops database of an older version applies the missing migrations in order, in one
   transaction, after a copy of the file;
2. MG-REQ-1547.2: creating missing tables is not a migration: a table that exists with another
   shape is migrated or refused, never left as it is;
3. MG-REQ-1547.3: a binary that opens an ops database of a newer version writes nothing to it
   and follows MG-REQ-1541.3.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1547_ops_schema_migrates_in_order`
- Decision: 0119

### MG-REQ-1548 · Released state is read by every later version

For each released version from 0.9 on, the repository MUST keep a fixture of its state: a
small project with its manifests, a pending record, its `.mergus/` files and its ops
database, written by that version. The tests read every fixture with the current code and
run it to a publication, after the migrations of MG-REQ-1541 and MG-REQ-1547. When a phase closes,
the specifier files the issue that adds the fixture of the released version.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1548_released_state_fixtures_are_read`
- Decision: 0119

### MG-REQ-1549 · The public Rust API is checked against the last release

The public API of `mergus-adapter` and of every crate that publishes a contract trait MUST be
compared with the last release tag in CI; a breaking change fails unless the release is a
major (MG-REQ-1796).

- Kind: process
- Phase: 0.9
- Verify: check `semver-checks`
- Decision: 0119

### MG-REQ-1552 · migrate can be run again

`mergus migrate` (MG-REQ-1541.2) MUST migrate the state of the previous minor version and of
its own minor version, so that an installer can run it after each upgrade (C6 DLV-11):

1. MG-REQ-1552.1: state with no `state_version` file was written by 0.8; 0.9 migrates it
   by writing the files, the `ops.contract` row and the pending record members of
   MG-REQ-1541.1, and never rewrites a manifest (MG-REQ-0245);
2. MG-REQ-1552.2: run again after an interruption, it completes the migration; run on state
   already migrated, it changes nothing and ends with 0;
3. MG-REQ-1552.3: the fixtures of MG-REQ-1548 start with one written by 0.8.0, and the tests
   also run `migrate` twice on each fixture and compare the state.

- Kind: behavior
- Verify: test `mg_req_1552_migrate_resumes_and_is_idempotent`
- Phase: 0.9
- Depends: MG-REQ-1541, MG-REQ-1547, MG-REQ-1548
- Decision: 0138
