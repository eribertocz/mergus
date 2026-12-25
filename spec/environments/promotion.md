---
id: environments-promotion
title: diff, promote and rollback
crate: mergus-runtime
phase: "0.8"
status: draft
depends_on: [environments-environments]
---

# Promotion

`diff`, `promote` and `rollback` read the current manifest of an environment: the one its
pointer `envs/<name>/latest` names (MG-REQ-1206.3). An environment whose pointer does not exist
stops each of them with `MG-1206` (MG-REQ-1229). Promotion moves manifests between environments
that share one gold store, so no data is copied (decision 0104).

### MG-REQ-1221 · diff

`mergus diff <env> <env>` MUST show changed models with their classification, schema changes,
the schema gate result, row and aggregate differences of affected tables, test results, and
the estimated cost of rebuilding versus reusing.

1. MG-REQ-1221.1: `mergus diff <from> <to>` compares the current manifests of two environments
   and changes nothing. It prints six sections in this order: Models, Schema, Schema gate,
   Rows, Tests and Cost. It exits 0 whatever the differences.
2. MG-REQ-1221.2: Models lists, sorted by name, each model whose `definition` differs between
   the two manifests, with its class `compatible` or `breaking` (MG-REQ-1204.3), `<from>` being the older
   manifest, or `added` or `removed` when only
   one manifest names it.
3. MG-REQ-1221.3: Schema lists, for each table of Models, each column added, removed, or whose
   logical type or nullability changed, from the `catalog_schema` documents of the two
   manifests.
4. MG-REQ-1221.4: Schema gate gives the `model_hash` of each manifest and whether they differ.
   A manifest exists only after its schema gate passed (MG-REQ-0901), so the gate is not run
   again.
5. MG-REQ-1221.5: Rows gives, for each table whose `physical` or pin differs, its row count on
   each side and the sum of each numeric column present on both sides without a PII label
   (MG-REQ-1035), each read at its pinned version (MG-REQ-0252).
6. MG-REQ-1221.6: Tests gives, for each model of Models, each test's status on each side from
   the `ops.quality` rows of the run that published each manifest (`run_id`).
7. MG-REQ-1221.7: Cost gives the count of tables `<to>` shares with `<from>` (same `physical`
   and pin), the count of the others, and the sum of the `duration_ms` of the `ops.steps` rows
   of those others in the run that published `<to>`: what a recomputation would cost.
8. MG-REQ-1221.8: with `--json` it prints one `mergus_diff` 1.0.0 document
   (`schemas/mergus_diff/v1/`): `contract`, `contract_version`, `from` and `to` (each
   {`environment`, `manifest_id`}), `models`, `schema`, `schema_gate`, `rows`, `tests` and
   `cost`, with the members of .2 to .7 in snake case.

- Kind: behavior
- Verify: test `mg_req_1221_diff_sections`
- Decision: 0093, 0104, 0125

### MG-REQ-1222 · Promote by compare-and-swap

`mergus promote <env> --to prod` MUST move the prod pointer only if prod is still at the
manifest the promotion was validated against; otherwise it MUST re-plan.

1. MG-REQ-1222.1: the source environment's gold MUST equal `prod`'s (MG-REQ-1206.2) and the
   source MUST NOT be `prod`; `--to` accepts only `prod`. Otherwise the command stops before
   any change with `MG-1208`, exit code 1, saying that promotion needs an environment that
   writes to the `prod` store, such as `staging`.
2. MG-REQ-1222.2: the manifest the promotion was validated against is the source manifest's
   `base_manifest_id` (MG-REQ-1209.2). When the `prod` pointer names it, the promotion is
   instant (MG-REQ-1223) and moves the pointer by compare-and-swap (MG-REQ-0247).
3. MG-REQ-1222.3: otherwise `promote` re-plans: it runs the source environment again, as
   `mergus run --env <env>` does, with every gate, then promotes the manifest that run
   published. It says so before it starts, and `--dry-run` prints that plan. When `prod` moves
   again before the pointer moves, it stops with `MG-1210`, exit code 4, retryable.
4. MG-REQ-1222.4: it prints the source and new `prod` manifest ids and the count of tables it
   points to. With `--json` it prints its events (MG-REQ-0296) and its `run_finished`; the
   command is `promote` in `ops.runs`, and its `run_id` is the new manifest's.

- Kind: behavior
- Verify: test `mg_req_1222_promote_compare_and_swap`
- Decision: 0104

### MG-REQ-1223 · Instant when prod did not move

When prod data did not advance, promotion MUST point prod to the verified physical tables
and versions without recomputing or copying. When it advanced, only the difference is
recomputed and every gate runs again.

1. MG-REQ-1223.1: the new `prod` manifest copies the source manifest's `catalogs`, `tables`,
   `schema_document_id`, `state_document_id`, `model_hash` and `source_commit` unchanged, with `environment`
   `prod`, `previous_manifest_id` and `previous_hash` from the current `prod` manifest, and its
   own `manifest_id`, `published_at`, `readable_until`, `run_id` and `hash`.
2. MG-REQ-1223.2: when it advanced, the run of MG-REQ-1222.3 recomputes only what MG-REQ-1203
   computes against the new `prod` manifest.

- Kind: behavior
- Verify: test `mg_req_1223_promotion_reuses_verified_tables`
- Decision: 0104

### MG-REQ-1224 · Coordinated model and data

When a change includes a new Ossie model, it MUST be validated in the source environment
against the new model and promoted together with the data.

The source run validates its catalog against its own `ossie/latest` in stage 6 (MG-REQ-0719.4)
and records it in `model_hash`; MG-REQ-1223.1 copies that `model_hash` and its documents, so
the model and the data reach `prod` in one pointer move and nothing is validated again.

- Kind: behavior
- Verify: test `mg_req_1224_model_and_data_promoted_together`
- Decision: 0104

### MG-REQ-1225 · Promote only from main

Promotion to prod MUST be accepted only from a commit on the main branch.

1. MG-REQ-1225.1: the manifest promoted MUST carry `source_commit` (MG-REQ-1209.3), and that
   commit MUST be reachable from `refs/heads/<branch>` or `refs/remotes/origin/<branch>`, where
   `<branch>` is `branch` of the `[promotion]` table of `project.toml`, default `main`. Mergus
   asks `git` through the `Process` port (`git merge-base --is-ancestor`).
2. MG-REQ-1225.2: a manifest without `source_commit`, a commit not reachable, a project outside
   a Git work tree or no `git` program stops the command before any change with `MG-1209`,
   exit code 1, naming the commit and the branch. The run of MG-REQ-1222.3 is checked the same
   way before it starts, from the working tree.

- Kind: behavior
- Verify: test `mg_req_1225_promote_requires_main_commit`
- Decision: 0104

### MG-REQ-1226 · Rollback

`mergus rollback <env>` MUST move the pointer to the previous manifest at once. The next
incremental run fills data that arrived in between.

1. MG-REQ-1226.1: the previous manifest is the first manifest, following `previous_manifest_id`
   from the current one, that has no withdrawn marker (MG-REQ-0256). When there is none, the
   command stops with `MG-1211`, exit code 1.
2. MG-REQ-1226.2: when that manifest's `readable_until` (MG-REQ-0255) has passed, the command
   stops with `MG-1212`, exit code 1, naming that time; nothing is changed.
3. MG-REQ-1226.3: it writes the marker of the current manifest with `replaced_by` the previous
   manifest and `reason` `rollback`, then moves the pointer to the previous manifest by
   compare-and-swap; a pointer moved meanwhile stops it with `MG-1213`, exit code 4,
   retryable, naming the manifest expected. Data is not touched.
4. MG-REQ-1226.4: it prints the withdrawn and the current manifest ids and the current one's
   `published_at`. With `--json` it prints one `mergus_rollback` 1.0.0 document
   (`schemas/mergus_rollback/v1/`), alone as MG-REQ-0261.1 says: `contract`,
   `contract_version`, `environment`, `withdrawn_manifest_id`, `manifest_id`, `published_at`
   and the boolean `dry_run`.
5. MG-REQ-1226.5: it confirms as MG-REQ-1307 says. `--dry-run` finds the manifests of .1 and
   .2, prints them as .4 with `dry_run` true, and changes nothing; it ends with the code .1 or
   .2 gives when either stops it.
6. MG-REQ-1226.6: it accepts `--idempotency-key` (MG-REQ-1313) and writes its journal and
   report (MG-REQ-1102.1, MG-REQ-1106.1); the command is `rollback` in `ops.runs`. Its exit
   codes are 0, 1, 3, 4 and 7. Its summary in `mergus_cli` (MG-REQ-1348) is "Move an environment
   back to its previous manifest.".

- Kind: behavior
- Verify: test `mg_req_1226_rollback_previous_manifest`
- Decision: 0104, 0130

### MG-REQ-1227 · Only prod and staging are scheduled

Only `prod` and `staging` MUST be scheduled (MG-REQ-0748.1); every other environment, `dev-*`
included, runs only on demand.

- Kind: behavior
- Verify: test `mg_req_1227_dev_not_scheduled`
- Decision: 0099

### MG-REQ-1228 · diff of a branch environment

`mergus diff` MUST accept a branch environment of MG-REQ-1208 as either side. Its row
differences MUST give, per affected table, the counts of rows added, removed and changed,
matched by the table's declared key; a table without a declared key gives only the row counts
of both sides. With `--json` it prints the same as a versioned contract document.

- Kind: behavior
- Verify: test `mg_req_1228_branch_diff_counts_by_key`
- Depends: MG-REQ-1208, MG-REQ-1221
- Phase: 0.13
- Decision: 0014, 0093

### MG-REQ-1230 · Two environments never write one table

From phase 0.12 an environment other than `prod` MUST write each gold model to a physical table that
no other environment writes: `<logical>__<h>__<e>`, where `<h>` is that of MG-REQ-1201.2 and `<e>` the
first 8 hexadecimal digits of the SHA-256 of the environment's name and, when the current `prod`
manifest names a table of this environment, of that manifest's id. So a promoted table is never written
again by where it came from. `promote` checks, at the moment it moves the pointer, that each table
still has the version its source manifest pins, and otherwise stops with exit code 4, retryable.

- Kind: behavior
- Phase: 0.12
- Verify: test `mg_req_1230_environments_write_their_own_tables`
- Depends: MG-REQ-1201, MG-REQ-1202, MG-REQ-1223
- Decision: 0173
