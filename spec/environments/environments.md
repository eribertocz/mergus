---
id: environments-environments
title: Environments as pointers, logical and physical tables
crate: mergus-runtime
phase: "0.7"
status: draft
depends_on: [contracts-manifest]
---

# Environments

An environment is only a pointer to a manifest. Data versions never change, so several
environments can point to the same data without copying it.

| Environment | Purpose | Writes to | Reads |
|---|---|---|---|
| `dev-<person>` | Iterate | Its own isolated store; its credential can never write prod | Prod gold read-only; every raw row, masked |
| `staging`, `ci-<n>` | Validate a change on real data | New physical tables in the prod store, invisible, with the prod identity | Prod |
| `prod` | What dashboards see | Gold | — |

```toml
[environments.dev]            # nothing to say: its own stores, on this computer
[environments.staging]        # shares the store of prod
[environments.partner]        # stores of its own
warehouse = { catalog = { secret = "partner" }, data = "s3://partner/sales" }
```

### MG-REQ-1201 · Logical and physical tables

A published model MUST have a stable logical name and one physical table per definition
version (hash of canonical code and configuration, without data versions), for example
`fact_sales__a3f9`. The manifest maps logical name → physical table → data version.

1. MG-REQ-1201.1: a model's definition hash is the lowercase hexadecimal SHA-256 of the
   canonical JSON (MG-REQ-0208) of the object `code`, `config` and `output_contract` exactly as
   in its fingerprint (MG-REQ-0743), plus `upstream`: each upstream model's name to its
   definition hash. From phase 0.9 it also takes, only when the model reads any, `parameters`,
   its project parameters as in its fingerprint (MG-REQ-0696, until phase 0.10), and `macros`, the name of each
   macro it uses to that macro's hash (MG-REQ-0644), from phase 0.10 each file of its `includes` to its hash. So an environment with another value, or a
   branch with another macro, computes the model instead of reading `prod`'s rows, and a model
   with neither keeps its hash. Raw tokens, data versions, run parameters and engine versions
   never enter it.
2. MG-REQ-1201.2: the physical table of a gold model is `<logical>__<h>`, where `<h>` is the
   first 8 characters of its definition hash. From phase 0.10 the text before the first dot of `physical`
   is the schema of the store that holds the table, and the rest its name: `gold.sales__a3f9c2d1` is
   `"gold"."sales__a3f9c2d1"`, never one identifier with a dot. The schema of the manifest says it. Summary tables keep their names of
   MG-REQ-0237.7 in this phase.
3. MG-REQ-1201.3: the manifest's table entry keeps `name` (logical) and `physical`, and gains
   the optional member `definition`, the full hash (`mergus_manifest` 1.2.0). The data version
   stays in `pin` and `data_version`.
4. MG-REQ-1201.4: when an earlier manifest of the environment maps the same `physical` to
   another `definition`, the run stops before writing with `MG-1204`, exit code 1.
5. MG-REQ-1201.5: every entry has its `definition`. Phase 0.10 removes what read the entries that
   had none (MG-REQ-1546.1).

From phase 0.10 `config` of .1 is `{}` but for `partitioned_by` (MG-REQ-0684.5).

- Kind: behavior
- Verify: test `mg_req_1201_physical_table_per_definition`
- Decision: 0093, 0158, 0201

### MG-REQ-1202 · Never write another definition's table

A run MUST NOT write a physical table of a different definition. When a model is unchanged,
environments share its physical table, but only `prod` writes to it; others read it pinned.

1. MG-REQ-1202.1: an environment other than `prod` never writes a physical table that the
   current `prod` manifest names. Its manifest copies that table's `prod` entry unchanged:
   `physical`, `definition`, `pin` and `data_version`, which is what pinned means;
2. MG-REQ-1202.2: a plan of such an environment that would write one stops before stage 5
   with `MG-1202`, exit code 1, naming the model and the physical table.

- Kind: behavior
- Verify: test `mg_req_1202_only_prod_writes_shared_tables`
- Decision: 0093

### MG-REQ-1203 · Reuse from prod

An environment MUST build only models whose definition changed and their affected
dependents; everything else MUST be read from prod pinned to its published version.

1. MG-REQ-1203.1: an environment other than `prod` reads the current `prod` manifest through
   the pointer `envs/prod/latest` of the `prod` gold location (MG-REQ-1206.2) when it plans;
2. MG-REQ-1203.2: a gold model whose definition hash equals the `definition` of its entry in
   that manifest is a `skip` step with reason `result_available`, and its upstream reads use
   that entry's pin. Every other model is computed; its dependents then have a new definition
   hash by MG-REQ-1201.1 and are computed too;
3. MG-REQ-1203.3: when `prod` has never published, every model is computed. When the `prod`
   gold location cannot be read, the run stops with `MG-1203`, exit code 3, retryable;
4. MG-REQ-1203.4: until phase 0.9 every environment reads the project's `[raw]`. From phase
   0.9 a `dev-*` environment reads its own (MG-REQ-1205.1); every other still reads `[raw]`, from
   phase 0.10 the store of `prod`.
5. MG-REQ-1203.5: until phase 0.14, a run of an environment whose gold differs from `prod`'s and
   whose plan both reuses a `prod` entry and computes a gold model publishes nothing: it ends
   after stage 5 with a `diagnostic` warning `MG-1205` naming the reused and the computed
   models, keeps its candidates in work, moves no pointer and exits with 0. A run that only
   reuses, or only computes, publishes as usual. A run whose gold equals `prod`'s follows
   MG-REQ-1209.
6. MG-REQ-1203.6: from phase 0.9, a `dev-*` environment never reuses a model that reads,
   directly or through other models, a raw table with a column decided `pseudonymize` or
   `allow`: it computes the model from its own raw. The pseudonyms of `prod` have another key,
   so they would join with none of dev's, and `allow` values of `prod` are not masked.

- Kind: behavior
- Verify: test `mg_req_1203_unchanged_models_read_from_prod`
- Decision: 0093, 0157, 0201

### MG-REQ-1209 · Mixed manifests in the prod store

An environment whose gold equals `prod`'s MUST publish a manifest that copies the `prod`
entries it reuses next to the tables it computed, and every manifest MUST say what it was
built from:

1. MG-REQ-1209.1: after the commit of step 2 of MG-REQ-0901, the `data_token` of each copied
   table at the new snapshot MUST equal the copied entry's, so one snapshot holds every entry
   (MG-REQ-0258). Otherwise `prod` wrote the table since the plan: the run stops with
   `MG-1207`, exit code 4, retryable, and nothing reaches readers (MG-REQ-0906).
2. MG-REQ-1209.2: the manifest of an environment other than `prod` carries
   `base_manifest_id`, the `manifest_id` of the `prod` manifest read by MG-REQ-1203.1, absent
   when `prod` had not published (`mergus_manifest` 1.4.0).
3. MG-REQ-1209.3: every manifest carries `source_commit`, the commit the run was built from,
   when the project is in a Git work tree whose `git status --porcelain` lists no change under
   the project directory when the run plans; otherwise, or when there is no `git` program, it
   is absent. Mergus asks `git` through the `Process` port.

- Kind: behavior
- Verify: test `mg_req_1209_mixed_manifest_in_prod_store`
- Phase: 0.8
- Depends: MG-REQ-1203, MG-REQ-0258
- Decision: 0097, 0104, 0201

### MG-REQ-1204 · Change classification

A change that alters only the form of a SQL model MUST rebuild nothing. Every other change of
a model MUST be classified compatible or breaking, from what the consumers of its table see.

1. MG-REQ-1204.1: the `code` of a `.sql` model, in its fingerprint (MG-REQ-0743) and its
   definition hash (MG-REQ-1201.1), is the canonical JSON text (MG-REQ-0208) of the tree the
   `SqlParser` port returns for the file (MG-REQ-0193), with every `query_location` and
   `query_location_length` member removed, and each list that DuckDB keeps without an order,
   such as that of `EXCLUDE`, sorted: the order it prints depends on the platform. Comments,
   whitespace, line ends and the case of keywords therefore change neither hash: such a
   change is form only, the model keeps its physical table, and it is skipped when its result
   is available (MG-REQ-0744.2).
2. MG-REQ-1204.2: the `code` of a `.py` model stays its text with CRLF turned into LF. Mergus
   does not analyse a Polars plan, so every change of that text is a change of the model. From phase
   0.10 it is the one of MG-REQ-0624, which leaves out comments and layout.
3. MG-REQ-1204.3: a model whose `definition` differs between two manifests is `breaking` when
   a column of its table in the older manifest's `catalog_schema` is missing from the newer
   one, changed logical type, or became nullable; otherwise it is `compatible`. Added columns
   and columns that became not nullable are compatible.
4. MG-REQ-1204.4: the class says what the table's consumers see, not what is rebuilt. A changed
   definition gives the model and every dependent a new definition hash (MG-REQ-1201.1), so
   each of them is computed under a new physical table, whatever its class.
5. MG-REQ-1204.5: on a project last run by 0.7 or earlier, the first run of 0.8 gives every
   `.sql` model a new fingerprint and definition hash, so it computes each of them once under
   a new physical table. The release notes of 0.8.0 say so.

- Kind: behavior
- Verify: test `mg_req_1204_change_classification`
- Phase: 0.8
- Decision: 0093, 0125

### MG-REQ-1205 · Dev raw holds every row, masked

A `dev-*` environment MUST receive every row of every raw table, never a sample, with
pseudonyms computed with the dev key and `allow` PII masked. In every rule `dev-*` includes the
name `dev`. The common case needs no key in `project.toml`:

1. MG-REQ-1205.1: raw and ops of a `dev-*` environment are its own, always local, in `raw/` and
   `ops/` of `mergus/dev/<h>/<environment>/` under the user cache directory (MG-REQ-0683.5, MG-REQ-1550.2),
   where `<h>` is the first 16 characters of the SHA-256 of the project root's absolute path.
   Only the running user can read them. The project's own raw and operations are neither
   opened nor written, and its credentials are not resolved. When either of the two is missing,
   every table loads again from the start. Every command that takes `--env` uses them. This
   `ops/` holds the registry of loads alone: the ops tables, the journals, the logs, the reports
   and the audit log stay in the project's ops directory (MG-REQ-0278.1), as in any environment.
2. MG-REQ-1205.2: `mergus run --env dev-<person>` fills it from the sources, never from another
   environment's raw. A source that is not copied into raw is read as in any environment.
3. MG-REQ-1205.3: a column decided `allow` is masked with the dev key (MG-REQ-1033.4) before
   raw is written, so equal values stay equal in every table: a text becomes the pseudonym of
   its value, with no form; an integer of any size becomes a `BIGINT` from 0 to 10^15 − 1, the
   first 8 bytes of the HMAC of its text, big-endian, modulo 10^15; a date or a timestamp
   becomes the first instant of its year, in its own type; any other type becomes NULL in its
   own type. NULL stays NULL. The column keeps its label `pii`.
4. MG-REQ-1205.4: when an `allow` column is the table's `key`, its `incremental` column or its
   delete column, each load of that table reads it whole, as a table without `key`
   (MG-REQ-0469.3), so no masked value is compared with a source; rows the delete column marks
   are left out before masking.

From phase 0.10 a `dev-*` environment has one store of its own in that place, `catalog.sqlite` and `data/`, with the registry of its loads inside (MG-REQ-0542).

- Kind: behavior
- Verify: test `mg_req_1205_dev_raw_all_rows_masked`
- Phase: 0.9
- Depends: MG-REQ-1033
- Decision: 0093, 0106, 0157, 0159, 0201

### MG-REQ-1206 · Per-environment configuration

`[environments.<name>]` MAY override only gold location, credentials and source bindings.
`--env <name>` selects the environment for any command.

1. MG-REQ-1206.1: `<name>` matches `^[a-z][a-z0-9-]{0,39}$`. In this phase a table
   `[environments.<name>]` holds only `gold`, a table with the keys of `[gold]` (`profile`,
   `location`, and the optional `catalog`, whose secret reference is the credential, and
   `data_path`). Source bindings come in phase 0.8. In phase 0.9 it may also hold
   `parameters` (MG-REQ-0693.2). From phase 0.10 `warehouse`, with the keys of `[warehouse]`, takes the
   place of `gold`: an environment with it has its own store, a `dev-*` one without it has it in the user cache directory
   (MG-REQ-1205.1), and any other one without it shares those of `prod`, where it writes only new tables (MG-REQ-1202). Any other key is an error of MG-REQ-0316;
2. MG-REQ-1206.2: `prod` always exists. Its gold is `[environments.prod].gold` when present,
   else `[gold]`. Another environment exists only when declared, and until phase 0.10 its gold is its own; from then on
   its store is the one that .1 says;
3. MG-REQ-1206.3: every command that reads `project.toml` takes `--env <name>`, default
   `prod`. An undeclared name stops the command with `MG-1201`, exit code 1, naming the
   closest declared name. The selected name is the `environment` of every event
   (MG-REQ-0296.5) and of `ops.runs`, and the pointer moved is `envs/<name>/latest` in that
   environment's gold;
4. MG-REQ-1206.4: environment sections take part in the precedence of MG-REQ-1309 as "the
   environment section of `project.toml`".

- Kind: behavior
- Verify: test `mg_req_1206_environment_overrides`
- Decision: 0093, 0201

### MG-REQ-1229 · An environment that never published

A command that reads the current manifest of an environment MUST stop with `MG-1206`, exit
code 1, naming the environment, when its pointer `envs/<name>/latest` (MG-REQ-1206.3) does
not exist: the environment never published. It changes nothing.

- Kind: behavior
- Verify: test `mg_req_1229_never_published_environment_stops`
- Phase: 0.8
- Decision: 0126

### MG-REQ-1207 · Cleanup by references

A physical table and its versions MUST be kept while any manifest of any environment uses
them or they are inside the rollback window. Temporary environments MUST be deleted when
their pull request closes or after a configurable idle time.

- Kind: behavior
- Verify: test `mg_req_1207_cleanup_by_reference`
- Phase: 0.14
- Decision: 0093

### MG-REQ-1208 · Branch environments

`mergus dev --branch` MUST create an isolated environment for the current Git branch, with the
dev raw of MG-REQ-1205 and no write access outside it, and MUST remove it when the branch
is merged or deleted. An agent tests a proposed change there before review (MG-REQ-0191).

- Kind: behavior
- Verify: test `mg_req_1208_branch_environment_is_isolated_and_cleaned`
- Depends: MG-REQ-1205, MG-REQ-0191
- Phase: 0.14
- Decision: 0010, 0093
