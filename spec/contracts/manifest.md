---
id: contracts-manifest
title: Publication manifest, pointer and catalog layout
crate: mergus-catalog
phase: "0.5"
status: draft
depends_on: [contracts-overview, MG-REQ-0140]
---

# Manifest and pointer

## 1. Layout

The catalog root is `mergus/published/` of the project (MG-REQ-0245.1); until phase 0.10, `<gold location>/catalog/`.

```
published/
  <encoded origin>/
    schema/<snapshot>.json
    state/<snapshot>.json
  integrity_checks/<model_hash>/<encoded origin>/<snapshot>.json
  manifests/<manifest_id>.json
  envs/<environment>/latest
  envs/<environment>/pending/     (records of publications under way or failed, MG-REQ-0902.2)
```

## 2. Manifest fields

The members of the manifest, of its objects and of the pointer, with their types, are in
[manifest-schema](manifest-schema.md) with MG-REQ-0253.

### MG-REQ-0245 · Immutable documents

Catalog documents and manifests MUST be stored under their identifier and never overwritten.
They MUST NOT be deleted while referenced by a pointer or inside the rollback window.

1. MG-REQ-0245.1: the catalog root is the directory or object-store prefix `catalog/` under
   the `location` of the environment's `[gold]` (MG-REQ-0521), whatever its `catalog` and
   `data_path`. Until environments exist, the environment is `prod` (MG-REQ-0296.5) and its gold
   is the `[gold]` of `project.toml`. From phase 0.10 it is `mergus/published/` of the project, or `published/` beside `gold/` when the data is in another place (MG-REQ-0538.4), in
   a folder or in an object store, so that who may read gold reads both, and the attach string of a catalog is that of MG-REQ-0532.
2. MG-REQ-0245.2: a catalog document whose `document_id` is {`origin`, `snapshot`}
   (MG-REQ-0211) is stored at `<encoded origin>/schema/<encoded snapshot>.json` or
   `<encoded origin>/state/<encoded snapshot>.json` under the root, and a manifest at
   `manifests/<manifest_id>.json`.
3. MG-REQ-0245.3: a value is encoded for a path by keeping the ASCII letters, digits, `-` and
   `_`, and writing every other byte of its UTF-8 text as `%` and two uppercase hexadecimal
   digits (RFC 3986 percent-encoding). `ducklake:prod` is `ducklake%3Aprod`.
4. MG-REQ-0245.4: the manifest fields `schema_document_id` and `state_document_id` hold the
   `document_id` objects of the two documents, so a reader finds them by MG-REQ-0245.2.

- Kind: behavior
- Verify: test `mg_req_0245_documents_never_overwritten`
- Decision: 0057

### MG-REQ-0246 · Atomic writes

Every document MUST be written atomically: temporary file plus rename on local disks, one
object write on object stores:

1. MG-REQ-0246.1: a writer MAY create, in the directory of the file it writes, working files
   whose names begin with `.`: a temporary file renamed onto the document, and, for the pointer,
   a lock file and the publisher lease (MG-REQ-0734). They are not part of the layout of §1.
2. MG-REQ-0246.2: a temporary file is renamed or removed before the write returns. One left by a
   crash is removed or overwritten by the next writer; the lock file MAY stay.
3. MG-REQ-0246.3: a reader of the catalog MUST ignore every entry whose name begins with `.`.
   Object stores need no working files other than the lease.

- Kind: behavior
- Verify: test `mg_req_0246_document_writes_are_atomic`

### MG-REQ-0247 · Publication order

A publication MUST write, in this order: the new `catalog_schema` if the structure changed,
the `catalog_state`, the manifest, and finally the pointer.

- Kind: behavior
- Verify: test `mg_req_0247_publication_write_order`

### MG-REQ-0248 · Pointer compare-and-swap

The pointer `envs/<environment>/latest` MUST be moved with compare-and-swap against the
`previous_manifest_id`. If another writer moved it first, the run MUST end with exit code 4
and no visible effect (INV-08):

1. MG-REQ-0248.1: the lost race is retryable after a new plan, as exit code 4 states
   (MG-REQ-0262): its diagnostic and `run_finished` carry `retryable: true`.
2. MG-REQ-0248.2: on a local disk the compare-and-swap holds an operating-system lock on a lock
   file beside the pointer (MG-REQ-0246.1) while it reads, compares and renames; the lock is
   released when the process ends, so a crash never leaves the pointer locked.

- Kind: behavior
- Verify: test `mg_req_0248_pointer_moves_by_compare_and_swap`
- Depends: MG-REQ-0147

### MG-REQ-0249 · Self-describing pin recipe

Each table entry MUST contain the pin recipe returned by its adapter (MG-REQ-0298), so that a
reader can read the exact version from the manifest alone.

- Kind: behavior
- Verify: test `mg_req_0249_manifest_alone_pins_every_table`
- Depends: MG-REQ-0298
- Decision: 0043

### MG-REQ-0251 · Data token per table

Each table entry MUST carry `data_token`, which changes whenever the table's data changed
since the previous manifest and stays equal when the table was not written:

1. MG-REQ-0251.1: levels A, A-ext and B: the native version at which the table last changed,
   not the newest version of the catalog;
2. MG-REQ-0251.2: levels C and C+: the identifier of the publication that last wrote the
   table, valid because only publication writes gold (INV-02);
3. MG-REQ-0251.3: level F (`live`): absent (MG-REQ-0253.6), and the entry is marked live.

A rewrite with identical rows MAY change it; between entries of one `physical` and `location`,
the only ones compared, equal tokens always mean equal data.

- Kind: behavior
- Verify: test `mg_req_0251_data_token_changes_only_with_data`
- Depends: MG-REQ-0911
- Decision: 0034

### MG-REQ-0252 · Pinned versions stay readable

Every version that a manifest inside the rollback window references MUST stay readable at
that version. Reading a version that has expired, or that does not exist, MUST fail with a
typed error naming the table and the version, never return other data:

1. MG-REQ-0252.1: when Mergus itself reads a pinned version (`diff`, `audit`, `rollback`), the
   error has its own next free `MG-02xx` code for an expired version and another for one that
   never existed, both
   exit code 1. A consumer reading the storage directly gets the storage's own error; it uses
   `readable_until` (MG-REQ-0255) to refuse such reads before it makes them.
2. MG-REQ-0252.2: Mergus tells the two apart from the manifests of the environment, not from
   the storage: when the adapter reports the version unavailable, the version is expired if a
   manifest of the environment's chain pins that table at that version, and never existed
   otherwise. A version that existed but no manifest pinned is reported as never existed.
   The adapter contract keeps one unavailable-version error.

- Kind: behavior
- Verify: test `mg_req_0252_expired_version_fails_typed`
- Depends: MG-REQ-0245, MG-REQ-0288
- Decision: 0034

### MG-REQ-0250 · Manifest hash chain

Each manifest MUST carry the hash of its predecessor and its own hash, so that
`mergus audit verify` can verify the chain of an environment.

1. MG-REQ-0250.1: `hash` is `sha256:` followed by the 64 lowercase hexadecimal digits of the
   SHA-256 of the canonical JSON (MG-REQ-0208) of the manifest without its `hash` member. Every
   other member, `previous_hash` included, is hashed.
2. MG-REQ-0250.2: `previous_hash` is the `hash` of the manifest named by
   `previous_manifest_id`, and null when that is null, for the first manifest of an
   environment. A null member is absent (MG-REQ-0253.6).
3. MG-REQ-0250.3: the manifest file holds exactly the canonical JSON of the whole manifest,
   `hash` included, so its bytes are deterministic (MG-REQ-0005) and its hash can be
   recomputed from the file alone.

- Kind: behavior
- Verify: test `mg_req_0250_manifest_chain_verifies`
- Decision: 0057

### MG-REQ-0254 · Engine and logical location

Each table entry MUST name its `engine` (`ducklake`, `iceberg`, `delta`, `parquet`, or for a
`connect` or `live` table the source's engine, such as `postgres`) and a logical `location`: the
catalog URL, path or object-store prefix the table is read from. A location MUST NOT contain a
credential, a secret reference or a query parameter that carries one. Every `location` of
`tables[]` and `catalogs[]` is checked as follows, and only by these checks:

1. MG-REQ-0254.1: a location is a URL `<scheme>://<authority>[<path>][?<query>][#<fragment>]`
   (RFC 3986), object-store URLs such as `s3://`, `gs://` and `abfss://` included; a local
   path; or one of these after an engine prefix, such as `ducklake:` or `ducklake:sqlite:`.
2. MG-REQ-0254.2: it MUST NOT contain the text `secret:` in any letter case (MG-REQ-1001).
3. MG-REQ-0254.3: it MUST NOT contain user information: for each `://` in it, the authority,
   the text after it up to the first `/`, `?`, `#` or the end, MUST NOT contain `@`. The one
   exception is the schemes `abfs`, `abfss`, `wasb` and `wasbs`, whose `<container>@<account>`
   is allowed when the part before `@` contains no `:`.
4. MG-REQ-0254.4: its parameters are the items of its query and of its fragment, split on
   `&`, and its keyword pairs: a run of ASCII letters, digits, `_` and `-` that starts the
   location or follows a space, a tab, `:` or `;`, and is followed by optional spaces and `=`,
   as in a libpq keyword string `host=db password=x`. The key of a parameter is its text
   before the first `=`, or all of it.
5. MG-REQ-0254.5: a key is percent-decoded, put in ASCII lower case with every `-` written
   `_`, and refused when it equals one of: `password`, `passwd`, `pwd`, `sslpassword`,
   `secret`, `client_secret`, `token`, `access_token`, `session_token`, `access_key`,
   `secret_key`, `accountkey`, `sharedaccesssignature`, `sas`, `sig`, `signature`,
   `x_amz_signature`, `x_amz_credential`, `x_amz_security_token`, `x_goog_signature`,
   `x_goog_credential`, `api_key`, `apikey`, `key`. Only whole keys match: `author`,
   `keyspace` or `monkey` never do, and a path segment such as `/key=1/` is not a parameter.
6. MG-REQ-0254.6: a refused location fails the publication before the manifest is written,
   with its own next free `MG-02xx` code, exit code 1. The error names the member (its JSON
   pointer, such as `/tables/3/location`), the check that failed and, for a parameter, its
   key, and never the value of the location or any part of it.
7. MG-REQ-0254.7: a credential needed to read a location is never in the manifest. Mergus
   resolves its own through secret references (MG-REQ-1001), and a consumer through its own
   configuration.
8. MG-REQ-0254.8: a DuckLake `catalogs[].location` is the metadata catalog attach string of
   the store (MG-REQ-0532): `ducklake:<file>`, `ducklake:sqlite:<file>` or
   `ducklake:postgres:<keyword string>` less the parameters of MG-REQ-0254.5, whose catalog is always in the schema `warehouse` (`META_SCHEMA`); `data_path` is
   the data files' directory or prefix; its table entries have its `location`. A DuckDB older
   than the pinned `duckdb` crate may not read it.

- Kind: behavior
- Verify: test `mg_req_0254_location_has_no_credentials`
- Decision: 0054, 0061, 0100

### MG-REQ-0255 · Readable until

Each manifest MUST carry `readable_until`: its publication time plus the environment's rollback
window (MG-REQ-0904). Every version it pins stays readable at least until then; a later change
of the window never shortens the guarantee of a manifest already published.

- Kind: behavior
- Verify: test `mg_req_0255_readable_until_is_kept`
- Decision: 0054

### MG-REQ-0256 · Withdrawn manifests

A rollback (MG-REQ-1226) MUST write `envs/<environment>/withdrawn/<manifest_id>.json` for each
manifest it withdraws, before it moves the pointer, with {`manifest_id`, `withdrawn_at`,
`replaced_by`, `reason`}. Manifests stay immutable; the marker is the signal.

- Kind: behavior
- Verify: test `mg_req_0256_rollback_marks_withdrawn`
- Phase: 0.7
- Decision: 0054

### MG-REQ-0257 · Documents are kept

Manifests and catalog documents (`schema` and `state`) MUST never be deleted, so the hash chain
verifies (MG-REQ-0250) and an audited query's SQL can be regenerated from the schema of its
time. Only table data versions expire, after the rollback window.

- Kind: behavior
- Verify: test `mg_req_0257_documents_never_deleted`
- Decision: 0054

### MG-REQ-0258 · One catalog version per DuckLake catalog

A reader pins a DuckLake catalog as a whole when it attaches it, so the manifest MUST give one
snapshot per DuckLake catalog at which every table entry of that catalog holds:

1. MG-REQ-0258.1: `catalogs[]` has one entry {`engine`: `ducklake`, `location`, `snapshot_id`}
   per distinct DuckLake `location` among `tables[]`, gold and `connect` alike.
2. MG-REQ-0258.2: a publication commits all the gold tables it writes in step 2 of MG-REQ-0901
   in one DuckLake snapshot, and all its summary tables in step 4 in one more (MG-REQ-0237.6).
   The gold entry's `snapshot_id` is the last of these snapshots (from phase 0.10 the only one, MG-REQ-0906), which holds the unchanged
   tables of step 2, or the previous manifest's when the publication wrote no gold table.
3. MG-REQ-0258.3: for an external DuckLake catalog, stage 2 pins one snapshot per catalog, and
   every `connect` table of that catalog is checked (MG-REQ-0912) and read at it.
4. MG-REQ-0258.4: the `pin.snapshot_id` of every table of a catalog equals that catalog's
   `snapshot_id`. A table's `data_token` is the snapshot at which it last changed, which is a
   catalog snapshot, never newer than `snapshot_id` (MG-REQ-0251.1).

- Kind: behavior
- Verify: test `mg_req_0258_one_snapshot_per_ducklake_catalog`
- Depends: MG-REQ-0251, MG-REQ-0253
- Decision: 0055, 0088, 0201

### MG-REQ-0259 · Freshness per table

Each table entry MUST carry `freshness` {`data_as_of`, `fresh`}, so that a reader shows how
current a table is without querying it:

1. MG-REQ-0259.1: `data_as_of`: the `_extracted_at` of the newest raw load that the table's
   rows were built from, RFC 3339 UTC. It is null for `connect` and `live` tables, whose loads
   Mergus does not see.
2. MG-REQ-0259.2: `fresh`: the model's `fresh` target as declared (such as `6h`), or null.
   A null member is absent (MG-REQ-0253.6).
3. MG-REQ-0259.3: a reader computes the age of the data as its own clock minus `data_as_of`.
   At publication, `health.status` is `stale` when that age exceeds `fresh`; from phase 0.8,
   when the table is in breach (MG-REQ-0732.1).

- Kind: behavior
- Verify: test `mg_req_0259_freshness_in_manifest`
- Depends: MG-REQ-0253
- Decision: 0055

### MG-REQ-0244 · ClickHouse tables are pinned by name

A ClickHouse gold table (level C) MUST be readable at the version a manifest pins:

1. MG-REQ-0244.1: each publication writes the table's rows to a new physical table
   `<physical>__<data_token>`, which is never changed afterwards. Then it moves the stable name
   `<physical>` onto it in one atomic exchange.
2. MG-REQ-0244.2: the entry's `pin` is `clickhouse_table` {`table`}, the physical table of the
   manifest's version. A reader reads that table, so no check before and after the read is
   needed. The stable name always serves the newest publication.
3. MG-REQ-0244.3: a physical table is dropped only once no manifest inside the rollback window
   references it (MG-REQ-0255).

- Kind: behavior
- Verify: test `mg_req_0244_clickhouse_pinned_by_table`
- Phase: 1.5
- Depends: MG-REQ-0251
- Decision: 0055
