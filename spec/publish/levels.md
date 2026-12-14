---
id: publish-levels
title: Publication levels by storage capability and safe degradation
crate: mergus-runtime
phase: "0.5"
status: draft
depends_on: [publish-sequence, storage-profiles]
---

# Levels

| Level | Storage | Strategy | MVP |
|---|---|---|---|
| A | Native versions (DuckLake, Iceberg, Delta) | Pinned read by version | DuckLake |
| A-ext | Same, written by another tool (`connect`) | Pin exact version; check it still exists at each publication | yes |
| B | Parquet in immutable folders | Pinned read by file list | after MVP |
| C+ | No versions, multi-table transaction (DuckDB file) | Safe degradation | after MVP |
| C | No versions, tables change separately (ClickHouse) | Atomic swap per table and safe degradation | after MVP |
| F | External without versions (`live`) | Schema only, no evidence | yes |

OLTP databases are never a managed gold store, nor `connect` or `live` tables: they can only
be `copy` sources (MG-REQ-0409).

### MG-REQ-0911 · Level per table

Every gold table MUST have a level from this table, computed at stage 2 and stored in the
manifest.

- Kind: behavior
- Verify: test `mg_req_0911_level_stored_per_table`

### MG-REQ-0912 · A-ext existence check

For A-ext tables, every publication MUST verify that the pinned version still exists; if not,
the table's evidence is withdrawn and an incident raised.

1. MG-REQ-0912.1: until the incident contract of `ops/` exists (phase 0.7), the incident is a
   warning with its own next free `MG-09xx` code, whose catalog file gives exit code 0, naming
   the table and the missing version. It is reported as a `diagnostic` event of severity
   `warning` and does not change the exit code, like MG-REQ-0428.4.

- Kind: behavior
- Verify: test `mg_req_0912_missing_external_version_is_a_warning`
- Decision: 0057

### MG-REQ-0913 · Safe degradation for C and C+

For levels C and C+, Mergus MUST first publish a reduced state that omits the affected
summaries, the base relations about to change and their checks; then change the data; then
rebuild summaries, run checks and publish the full state.

1. MG-REQ-0913.1: levels C and C+ come with their adapters in phase 1.2 (`roadmap.md`); no
   gold adapter before then has them. That phase also specifies how the reduced publication
   relates to MG-REQ-0902, MG-REQ-0706, INV-01 and INV-08, which move the pointer only after
   the data commit, and gives the reduced `catalog_state` its own document identifier
   (MG-REQ-0211, MG-REQ-0253).

- Kind: behavior
- Verify: test `mg_req_0913_safe_degradation_sequence`
- Phase: 1.2

### MG-REQ-0914 · OLTP never as gold

Configuring an OLTP database as a managed gold store MUST be a validation error.

- Kind: behavior
- Verify: test `mg_req_0914_oltp_gold_rejected`
- Phase: 1.2
- Decision: 0057
