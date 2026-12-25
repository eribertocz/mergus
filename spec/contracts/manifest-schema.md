---
id: contracts-manifest-schema
title: Manifest schema and member types
crate: mergus-catalog
phase: "0.5"
status: draft
depends_on: [contracts-manifest, contracts-overview]
---

# Manifest schema

The schema subset of `schemas/README.md` gives every node one type and no pattern. The tables
below give each member its type; a member with a condition in "Absent when" is optional in the
schema and every other member is required (MG-REQ-0253.6). Formats named in the "Type" column
are those of MG-REQ-0253.8.

## 1. Manifest

| Member | Type | Absent when | Content |
|---|---|---|---|
| `contract` | string, `mergus_manifest` | never | MG-REQ-0253.5 |
| `contract_version` | integer, `1` | never | Major version (MG-REQ-0204) |
| `manifest_id` | string, id | never | MG-REQ-0253.5 |
| `environment` | string | never | Environment name |
| `previous_manifest_id` | string, id | first manifest of the environment | The manifest it replaces |
| `base_manifest_id` | string, id | `prod` manifests; `prod` had not published when the run planned; minor versions before 1.4.0 | The `prod` manifest the run reused from (MG-REQ-1209.2) |
| `source_commit` | string, 40 lowercase hexadecimal digits | the project was not a clean Git work tree (MG-REQ-1209.3); minor versions before 1.4.0 | The commit the run was built from |
| `schema_document_id`, `state_document_id` | document id | never | The catalog documents it publishes (MG-REQ-0245.4) |
| `published_at`, `readable_until` | string, time | never | Publication time and rollback-window end (MG-REQ-0255) |
| `catalogs[]` | array of catalog | never; empty when no table is in a DuckLake catalog | MG-REQ-0258 |
| `tables[]` | array of table entry | never | One entry per gold, `connect` and `live` table |
| `model_hash` | string, model hash | never | Ossie model hash the catalog was validated against |
| `run_id` | string, id | never | Run that produced it |
| `mergus_version` | string | never | Version that produced it, as in the plan |
| `previous_hash` | string, hash | first manifest of the environment | MG-REQ-0250.2 |
| `hash` | string, hash | never | MG-REQ-0250.1 |

## 2. Objects

| Object | Member | Type | Absent when |
|---|---|---|---|
| document id | `origin` | string, non-empty (MG-REQ-0211.1) | never |
| document id | `snapshot` | string, version | never |
| catalog | `engine` | string, `ducklake` | never |
| catalog | `location` | string (MG-REQ-0254) | never |
| catalog | `data_path` | string (MG-REQ-0254.8) | in documents of a minor version before 1.3.0 |
| catalog | `snapshot_id` | string, version | never |
| table entry | `name`, `physical` | string | never |
| table entry | `level` | string: `A`, `A-ext`, `B`, `C`, `C+` or `F` | never |
| table entry | `engine`, `location` | string (MG-REQ-0254) | never |
| table entry | `encrypted`, `live` | boolean | never |
| table entry | `data_version` | string, version (MG-REQ-0253.7) | levels C, C+ and F |
| table entry | `data_token` | string (MG-REQ-0251); a version for levels A, A-ext and B | level F |
| table entry | `row_count` | integer, from 0 | level F |
| table entry | `freshness`, `pin`, `quality`, `health` | object of the same name | never |
| freshness | `data_as_of` | string, time (MG-REQ-0259.1) | `connect` and `live` tables, or no raw load |
| freshness | `fresh` | string, duration (MG-REQ-0259.2) | the model declares none |
| pin | `kind` | string: `ducklake_snapshot`, `iceberg_snapshot`, `delta_version`, `parquet_files`, `connect`, `clickhouse_table` or `live` | never |
| pin | `snapshot_id` | string, version | `kind` is not `ducklake_snapshot` or `iceberg_snapshot` |
| pin | `version` | string, version | `kind` is not `delta_version` or `connect`; `connect` without a version |
| pin | `files` | array of strings, paths relative to `location` with `/` | `kind` is not `parquet_files` |
| pin | `table` | string | `kind` is not `clickhouse_table` |
| quality | `status` | string: `passed`, `warned` or `failed` | never |
| quality | `passed`, `warned`, `failed` | integer, from 0 | never |
| health | `status` | string: `healthy`, `stale` or `degraded` | never |
| health | `reason` | string | the status has no reason |
| pointer | `manifest_id` | string, id | never |
| pointer | `moved_at` | string, time | never |

### MG-REQ-0253 · Manifest schema

The manifest MUST validate against the published JSON Schema
`schemas/mergus_manifest/v1/schema.json`, which ships with valid and invalid examples and
follows contract versioning (MG-REQ-0204). Each `tables[]` entry has exactly:

1. MG-REQ-0253.1: `name` (logical), `physical`, `level` (`A`, `A-ext`, `B`, `C`, `C+`, `F`),
   `engine` and `location` (MG-REQ-0254), `encrypted`, `data_version`, `data_token`
   (MG-REQ-0251), `row_count` (null for `live`), `live` (boolean), `freshness`
   (MG-REQ-0259).
2. MG-REQ-0253.2: `pin`, the recipe of MG-REQ-0249: an object with `kind` and its fields:
   `ducklake_snapshot` {`snapshot_id`}, `iceberg_snapshot` {`snapshot_id`}, `delta_version`
   {`version`}, `parquet_files` {`files`: paths relative to `location`}, `connect` {`version`
   or null}, `clickhouse_table` {`table`} (MG-REQ-0244), `live` {}.
3. MG-REQ-0253.3: `quality` {`status`: `passed`, `warned` or `failed`; `passed`, `warned`,
   `failed`: counts of tests} and `health` {`status`: `healthy`, `stale` or `degraded`;
   `reason`: text or null}.
4. MG-REQ-0253.4: the pointer `envs/<environment>/latest` is a JSON document {`manifest_id`,
   `moved_at`}, validated by `schemas/mergus_manifest/v1/latest.schema.json`.
5. MG-REQ-0253.5: `contract` is `mergus_manifest`, the contract name in snake case like every
   Mergus contract, and `manifest_id` is 32 lowercase hexadecimal characters, not all zero,
   drawn from the `Random` port when the manifest is built, like `run_id` (MG-REQ-0296.1).
6. MG-REQ-0253.6: every member has the type of the tables of this file, and every object is
   closed. A member that a rule of the manifest calls null is absent from the document: the
   schema lists it as optional, and a manifest or pointer never holds the JSON value `null`.
7. MG-REQ-0253.7: `data_version` is the native version that the entry's `pin` reads, the
   `version` of the adapter's recipe (MG-REQ-0298.3): it equals `pin.snapshot_id` or
   `pin.version`. Every version is a string holding the decimal digits of the storage's
   integer version (a DuckLake or Iceberg snapshot id, a Delta version), never a JSON number:
   RFC 8785 keeps integers exact only up to 2^53, and Iceberg snapshot ids exceed it.
8. MG-REQ-0253.8: the formats are: id, 32 lowercase hexadecimal characters, not all zero
   (MG-REQ-0296.1); time, RFC 3339 in UTC with milliseconds and `Z` (MG-REQ-0296.3), and
   `data_as_of` is `_extracted_at` truncated to milliseconds; hash, `sha256:` and 64
   lowercase hexadecimal digits (MG-REQ-0250.1); model hash, the `model_hash` of
   `integrity_checks` copied verbatim (MG-REQ-0214); duration, MG-REQ-0366.5. The schema types
   them as strings and states the format in each `description`. Before the manifest is
   emitted, `mergus-contracts` checks every format, and that `pin` has exactly the members of
   its `kind` (MG-REQ-0253.2); a manifest that fails is not emitted (MG-REQ-0203).

- Kind: behavior
- Verify: test `mg_req_0253_manifest_validates_against_schema`
- Decision: 0054, 0057, 0060, 0104

### MG-REQ-0220 · The manifest of a project without metrics

A publication with no semantic model (MG-REQ-0751) MUST write a manifest of `contract_version` 2,
which is version 1 without the member `model_hash`:

1. MG-REQ-0220.1: its schema is `schemas/mergus_manifest/v2/schema.json`. Every other member, format
   and rule of this file and of `contracts/manifest.md` is the same, and a member added to one
   version is added to the other in the same release;
2. MG-REQ-0220.2: a publication with a semantic model goes on writing version 1, unchanged, so no
   consumer of today breaks. A consumer that answers metrics refuses version 2 by its number, and
   has nothing to answer from it;
3. MG-REQ-0220.3: every command of Mergus reads both, in one chain of an environment. The pointer
   document does not change.

- Kind: behavior
- Phase: 0.10
- Verify: test `mg_req_0220_manifest_without_metrics`
- Depends: MG-REQ-0204, MG-REQ-0253
- Decision: 0173
