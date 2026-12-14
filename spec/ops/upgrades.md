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

The state format MUST have its own version. A binary newer than the state MUST require
`mergus migrate`, which backs up first and supports `rollback`; a binary older than the state
MUST refuse to run with a clear message.

- Kind: behavior
- Verify: test `mg_req_1541_state_version_checked`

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
