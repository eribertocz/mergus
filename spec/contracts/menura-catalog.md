---
id: contracts-menura-catalog
title: Producing catalog_schema and catalog_state for Menura
crate: mergus-catalog
phase: "0.5"
status: draft
depends_on: [contracts-overview]
---

# Menura catalog

Menura owns these contracts; its specification (`spec/contracts/catalog.md` in the Menura repository) is the source of
truth. Mergus is the producer. Where this file and Menura's specification differ, Menura's
wins and this file is a defect.

| Document | Contains | Menura uses it from |
|---|---|---|
| `catalog_schema` | Relations, columns, logical types, nullability | 0.2.0 |
| `catalog_state` | Versions per relation and period, summary builds, check results | 0.6.0 |

Mergus is pinned to Menura 1.3.0 (MG-REQ-0299, decisions 0058 and 0074), whose contracts are
frozen at major version 1 (decision 0053), so it always emits both documents. In that release
`catalog_schema` has contract version 1.1.0, `catalog_state` 1.2.0 (Menura CAT-2.1),
`integrity_checks` 1.5.0 and `migration_report` 1.0.0; earlier minor versions are still
accepted. Mergus writes each document with its own version.

### MG-REQ-0210 · Documents follow Menura's schema

Mergus MUST emit both documents valid against the JSON Schemas of the Menura release it is
pinned to, selected by `contract` and `contract_version`, never by `$id` URL. Validation runs
at both levels (schema and Menura's semantic rules CAT-8) before publication.

1. MG-REQ-0210.1: the JSON Schemas are the vendored copies of MG-REQ-0299.2; Mergus validates
   each document against them itself, before it runs Menura.
2. MG-REQ-0210.2: the semantic level (CAT-8) of `catalog_schema` is checked by running Menura
   `validate` on it, as MG-REQ-0230 describes; a schema Menura reports an error for is not
   published. `validate` takes no `catalog_state` (MG-REQ-0230.1).
3. MG-REQ-0210.3: Mergus checks the CAT-8 rules of a `catalog_state` itself, against the
   `catalog_schema` it names, before publication:
   - CAT-8.1: each `source` appears once;
   - CAT-8.4: each `source` is a relation of that schema;
   - CAT-8.6: each period is in the canonical form of its grain (the relation's
     `partitioning` grain, or the grain its shape denotes where none is declared), names a real
     calendar date or ISO week, and is not repeated in its list; in `checks[].verified` each
     pair of `source` and period appears once.

   A violation is a defect of Mergus, which builds the state: the error is the next free
   MG-02xx code, exit code 10, not retryable, naming the relation and the CAT-8 rule, and
   nothing is published. CAT-8.9 is the producer guarantee of MG-REQ-0212 and MG-REQ-0213,
   kept by building the period tokens from the data, not by a separate check. CAT-8.7 and
   CAT-8.8 apply only to `aggregate_build`, which Mergus does not write before MG-REQ-0237's
   phase (MG-REQ-0237.3); they are checked from then.

- Kind: behavior
- Verify: test `mg_req_0210_catalog_valid_against_pinned_menura`
- Depends: MG-REQ-0299
- Decision: 0057, 0064

### MG-REQ-0211 · Document identity

Each document MUST carry `document_id = {origin, snapshot}`. `origin` is stable ASCII naming
the storage and environment (for example `ducklake:prod`). `snapshot` is the real storage
version where the data was last written. A new document always gets a new `document_id`.

1. MG-REQ-0211.1: `origin` is `<engine>:<environment>`: the `engine` of the environment's gold
   (`ducklake` in the MVP, MG-REQ-0254) and the environment name, such as `ducklake:prod`.
2. MG-REQ-0211.2: a publication whose document would equal, byte by byte, the stored one of its
   snapshot uses the stored one. One whose document differs while it writes no gold table, such as
   that of a deleted model, first commits a snapshot of its own in gold that changes no row.

- Kind: behavior
- Verify: test `mg_req_0211_document_id_is_origin_and_storage_snapshot`
- Decision: 0057, 0163

### MG-REQ-0212 · Producer guarantees

Mergus MUST keep Menura's producer guarantees CAT-7.1.1 to CAT-7.1.5: a token is never reused
for different data; `schema_document_id` names exactly the schema the state is consistent
with; `aggregate_build.definition_hash` is the hash Menura computed; `integrity_check`
reports the result of the query Menura generated over the versions in `verified`;
`partitions.versions` lists every period with rows.

1. MG-REQ-0212.1: Mergus also keeps CAT-7.1.6 to CAT-7.1.9 of the pinned release: a check
   result reports only a check that ran to completion (MG-REQ-0235), and a summary without a
   completed check on its current build is omitted; `aggregate_build.time_zone` is the time
   zone bound for the build and its check (MG-REQ-0237.2); `aggregate_build.built_from` lists
   every base period the summary was built from, and only those; `aggregate_build` describes
   the rows the summary holds when the state is published.

- Kind: behavior
- Verify: test `mg_req_0212_producer_guarantees_hold_across_publications`
- Decision: 0058

### MG-REQ-0213 · Tokens per period

A change to any row of a period, including a partial correction, MUST produce a new token for
that period. A period without changes MUST keep its token. A period left without rows MUST
leave the list.

1. MG-REQ-0213.1: a period "without changes" is one the run did not write (MG-REQ-0142.1). A
   period the run rewrote with identical rows gets a new token, which CAT-7.1.1 allows: a token
   is never reused for different data.

- Kind: behavior
- Verify: test `mg_req_0213_period_tokens_track_row_changes`
- Depends: MG-REQ-0142
- Decision: 0065

### MG-REQ-0218 · Relation versions are the data tokens

Versions in `catalog_state` MUST come from the manifest's data tokens (MG-REQ-0251), never
from the snapshot of the whole catalog:

1. MG-REQ-0218.1: a relation that is not partitioned carries `version`, and its
   `version.snapshot` MUST equal the table's `data_token`;
2. MG-REQ-0218.2: a partitioned relation carries `partitions`, not `version`, with the period
   tokens of MG-REQ-0213, and the table's `data_token` MUST change if and only if the token of
   some period changes.
3. MG-REQ-0218.3: a gold relation is partitioned exactly when its model has `partition_by`
   (`model/refresh.md`): `partitions.column` is the `partition_by` column, `partitions.grain` its
   grain, and `partitions.versions` lists every period with rows, with its token of MG-REQ-0213.
   Stage 6 builds them in every `catalog_state` it writes.
4. MG-REQ-0218.4: from phase 0.10 it is so when its declaration has `parts` with `every`: the column is that of `by` and the grain that unit.

- Kind: behavior
- Verify: test `mg_req_0218_relation_versions_are_data_tokens`
- Depends: MG-REQ-0213, MG-REQ-0251
- Decision: 0034, 0088, 0201

### MG-REQ-0219 · Live relations are omitted from the state

Until phase 0.10, relations of `live` tables (level F) MUST be omitted from `catalog_state`. They MUST NOT be
listed without a version, which CAT-5 rejects for the whole state, nor with a fixed or reused
version (CAT-7.1.1). Before publication, Mergus MUST check against the manifest that every
relation of the schema missing from the state is `live`, and that every relation that is not
`live` is listed; any other result fails the publication with a typed error that names the
relation.

1. MG-REQ-0219.1: a relation's `source` is the logical `name` of its manifest table, never
   `physical`; the executor resolves it to the physical table and version (`contracts/consumers.md`).
   The check matches each relation to the manifest table whose `name` equals its `source`, and a
   relation with no such table fails the same way.
2. MG-REQ-0219.2: Mergus builds the schema, the state and the manifest itself, so a failed check is
   a defect of Mergus: the error is the next free MG-02xx code, exit code 10, not retryable.
3. MG-REQ-0219.3: a relation whose evidence is withdrawn under MG-REQ-0903 or MG-REQ-0912 is
   also omitted from the state. The check counts it with the `live` ones: it passes for a
   relation that is missing and withdrawn, and fails for one that is withdrawn but still listed.

- Kind: behavior
- Verify: test `mg_req_0219_live_relations_omitted_and_others_listed`
- Depends: MG-REQ-0218, MG-REQ-0251
- Decision: 0034

### MG-REQ-0214 · Hashes are copied, never computed

Hashes that Menura defines (`definition_hash`, `model_hash`) MUST be copied verbatim from
Menura's documents. Mergus MUST NOT compute them.

- Kind: behavior
- Verify: test `mg_req_0214_menura_hashes_copied_verbatim`

### MG-REQ-0215 · Type mapping

Storage types MUST map to catalog logical types as follows; any other type maps to
`unsupported` and Mergus warns when a gold model uses it.

| Storage type | Logical type |
|---|---|
| TINYINT, SMALLINT, INTEGER, BIGINT, HUGEINT (and unsigned) | `integer` 8/16/32/64/128, signed or unsigned |
| DECIMAL(p,s) | `decimal(p,s)` |
| FLOAT, DOUBLE | `float` 32, 64 |
| VARCHAR, BLOB, UUID, BOOLEAN | `text`, `binary`, `uuid`, `boolean` |
| DATE, TIME, INTERVAL | `date`, `time`, `interval` |
| TIMESTAMP, TIMESTAMP_S/_MS/_NS | `timestamp` us, s, ms, ns, without zone |
| TIMESTAMPTZ | `timestamp` us, with zone |
| LIST of a mappable type | `list(element)` |

- Kind: behavior
- Verify: test `mg_req_0215_type_mapping_table`

### MG-REQ-0216 · Nullability is honest

`nullable` MUST be `true` unless Mergus enforces NOT NULL on the column; when declared NOT
NULL, Mergus MUST guarantee it before publication.

1. MG-REQ-0216.1: a column is declared NOT NULL when a blocking `not_null` test of its model
   (a `checks` entry without prefix or with `block`, MG-REQ-0801) names it, directly or by
   pattern. Such a test blocks the publication when it fails (MG-REQ-0803), which is the
   guarantee; its column has `nullable = false`.
2. MG-REQ-0216.2: every other column has `nullable = true`, including one covered only by a
   `warn not_null` test, and one that is never null in the data but has no blocking test.
3. MG-REQ-0216.3: a table the publication does not write again keeps the nullability of its
   relation in the current `catalog_schema`. The relations are listed by name, so the order never
   depends on what a run computed.
4. MG-REQ-0216.4: from phase 0.10 such a column is one with `required: true` or of the `key`, in the declaration.

- Kind: behavior
- Verify: test `mg_req_0216_not_null_enforced_when_declared`
- Depends: MG-REQ-0801, MG-REQ-0803
- Decision: 0057, 0163, 0201

### MG-REQ-0217 · Contract names follow Menura's rename

Until Menura releases its alias version, Mergus MUST emit `semantic_compiler.*` names; from
that release, only `menura.*`. The switch MUST be a change of the constants of
MG-REQ-0207 and the CI matrix MUST test against the current and the next Menura release.

1. MG-REQ-0217.1: the pinned Menura 1.3.0 (MG-REQ-0299) comes after that release, so Mergus
   emits only `menura.*` names. Each vendored schema of MG-REQ-0299.2 accepts a `menura.<name>`
   and, through major version 1, a former `semantic_compiler.<name>`; Mergus uses only the
   first. The names are `menura.catalog_schema` and `menura.catalog_state`, which Mergus
   emits, and `menura.integrity_checks`, `menura.validation_report` and
   `menura.migration_report`, which it reads (MG-REQ-0299.5). Each is written once as a
   constant of MG-REQ-0207; no `semantic_compiler.*` name is emitted.
2. MG-REQ-0217.2: "the current and the next release" are the pinned release and the newest
   published Menura release of the same major version, when it is newer. The CI matrix runs
   the contract tests against both.
3. MG-REQ-0217.3: the newer release is a fixed version, never looked up on the network,
   written once as `MENURA_NEXT_VERSION` in `.github/workflows/ci.yml`. It changes only by a
   specification change that names it, followed by an owner pull request (MG-REQ-1723). While
   the pin is the newest 1.x release, the variable is empty and the matrix
   runs the pin alone. The job installs the newer release by MG-REQ-0299.3 with its own tag;
   nothing of it is vendored, and Mergus still validates every document against the pin's
   vendored schemas (MG-REQ-0299.5). The job proves only that the newer Menura accepts the
   documents Mergus emits and that Mergus accepts the documents it prints.

- Kind: behavior
- Verify: test `mg_req_0217_contract_names_from_constants`
- Depends: MG-REQ-0299
- Decision: 0053, 0057, 0058, 0059
