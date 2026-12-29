---
id: run-plan
title: Fingerprints and the plan artifact
crate: mergus-plan
phase: "0.2"
status: draft
depends_on: [run-stages]
---

# Plan

### MG-REQ-0711 · Fingerprint contents

A model's fingerprint MUST be the SHA-256 of the canonical JSON of: its code and effective
configuration; the versions of all its inputs (raw tokens, fingerprints of upstream models,
versions of connected sources, seed hashes, used macros and `lib` modules, from phase 0.10 the files of `includes` in their place); the run
parameters it uses; the versions of DuckDB, Polars and pinned Python packages (from phase 0.10 of DuckDB alone, MG-REQ-0627.5); and the
version of its output contract:

1. MG-REQ-0711.1: the raw token of a table is the `load_id` of its last `ok` load that added,
   changed or deleted a row in raw, `null` before the first. A load that changes nothing keeps the
   token. A `full` load that cannot tell, for lack of a key, gives a new one, and so does every load
   of a table with `raw = false`, until phase 0.10.
2. MG-REQ-0711.2: `run`, `backfill` and every command that executes use the tokens as they are after
   the extractions of the run (MG-REQ-0704.3), so that a new row in a source always recomputes the
   models that read it, directly or through others. `plan` and `--dry-run` extract nothing: they use
   the tokens of the last loads, and say for each step that a run extracts its sources first and may
   compute it.
3. MG-REQ-0711.3: a table read without a token is an internal error, never a `null` accepted in
   silence.
4. MG-REQ-0711.4: from phase 0.10 the declaration is part of the code, but for what does not change the table (MG-REQ-0678). A model with `repeatable: false` has no result that serves another run (MG-REQ-0669.1), and what reads it takes the
   hash of its rows in place of its fingerprint. `plan` and `why` give the reason: "it is not repeatable".

- Kind: behavior
- Verify: test `mg_req_0711_fingerprint_changes_with_each_input`
- Verify: test `mg_req_0711_new_source_rows_reach_gold`
- Decision: 0148, 0189, 0190, 0201

### MG-REQ-0712 · Skip unchanged work

A model whose fingerprint equals that of an available result (in gold or work) MUST be
skipped and its result reused. A published model that is skipped while its gold table does not
hold that result, as after a run that failed before publishing or after a rollback, MUST be
published from it: a run never leaves old rows as if they were current. For this, each table entry
of the manifest has the optional member `fingerprint`, that of the result it holds (`mergus_manifest`
1.5.0); an entry without it counts as another result.

- Kind: behavior
- Verify: test `mg_req_0712_unchanged_model_skipped`
- Decision: 0164

### MG-REQ-0713 · Plan decisions

The plan MUST record, per model: skip or compute (full or which periods), segments, boundary
columns and transport, Polars level, write strategy, parallel group, and what the publication
will contain; each decision with its reason.

- Kind: behavior
- Verify: test `mg_req_0713_plan_records_decisions_and_reasons`

### MG-REQ-0714 · Plan is an immutable artifact

The plan MUST be an immutable JSON document identified by its hash (`plan_id`), valid against
the `mergus_plan` contract (MG-REQ-0742). `mergus plan` writes it without executing.

- Kind: behavior
- Verify: test `mg_req_0714_plan_is_hashed_artifact`

### MG-REQ-0715 · Plan is deterministic

The same project and the same input versions MUST produce a byte-identical plan.

- Kind: behavior
- Verify: test `mg_req_0715_plan_byte_identical`
- Depends: MG-REQ-0005

### MG-REQ-0716 · Parallelism within the budget

Independent branches MUST run in parallel only while the resource budget allows; otherwise
in series. Until the governor of MG-REQ-1501, each DuckDB session of a run gets an equal share,
between the models that can run at once, of 70 % of the memory and of all the processors of the
machine or of its container, at least one processor each; and the result of a step that does not fit
in a share is read from disk, never copied into memory whole. The models that can run at once are
those the plan computes and its dependencies let run together, never more than `max_parallel`: a
run of one model, a chain of models, and what runs beside no model, such as an extraction, get the
whole of it.

- Kind: behavior
- Verify: test `mg_req_0716_parallelism_respects_budget`

### MG-REQ-0717 · Selection never runs on stale data silently

When a selection leaves out an upstream model whose result is stale, the plan MUST say so
and propose the selector that includes it. A run MUST NOT compute a model from a stale input:

1. MG-REQ-0717.1: an upstream model left out that has an available result with its current fingerprint
   is read from it, wherever it is: work, the stored intermediates or gold.
2. MG-REQ-0717.2: one that has none and is not published (MG-REQ-0103) is computed too: the plan
   lists its step, and the human output says which selected model needs it.
3. MG-REQ-0717.3: one that has none and is published stops the run before anything is computed, with
   the next free `MG-07xx` code and exit code 1, naming it and the selector that includes it, such as
   `+orders`. `plan` gives it as a warning.
4. MG-REQ-0717.4: `backfill` follows the same points.

5. MG-REQ-0717.5: from phase 0.10 stale means with respect to the last complete raw (MG-REQ-0757.2).

- Kind: behavior
- Verify: test `mg_req_0717_stale_upstream_reported`
- Decision: 0201

## Phase 0.2

Before storage (0.3) and execution (0.4), the plan holds only the decisions below. Segments,
boundaries, Polars levels, write strategies and publication contents of MG-REQ-0713 arrive as
optional fields in later phases (a minor contract change).
- Decision: 0163

### MG-REQ-0742 · The plan contract

The plan contract MUST be named `mergus_plan`, live in `schemas/mergus_plan/v1/` and start at
version `1.0.0`. A plan has `contract`, `contract_version`, `plan_id`, `mergus_version`,
`environment` (MG-REQ-0296.5), `max_parallel`, `selected` (model names), `steps` and
`stale_upstream`. A step has `model`, `model_id` (MG-REQ-0368), `fingerprint`, `inputs`
(the resolved references of MG-REQ-0373, from phase 0.10 the tables of `inputs`, lowercase, one per target, `raw.` kept, sorted; `[]`
for a Python model in 0.2), `action` (`compute` or `skip`), `reason`, `refresh`
(`full` in 0.2) and `parallel_group`. Every list is sorted by byte order unless stated.

- Kind: behavior
- Verify: test `mg_req_0742_plan_contract_fields`
- Phase: 0.2
- Decision: 0026, 0201

### MG-REQ-0743 · plan_id and fingerprints

`plan_id` MUST be the lowercase hexadecimal SHA-256 of the canonical JSON (MG-REQ-0208) of the
plan without `plan_id`. A fingerprint (MG-REQ-0711) MUST be the same encoding of the object
`code` (the model file's text with CRLF turned into LF; from phase 0.8, the code of
MG-REQ-1204.1 and MG-REQ-1204.2), `config` (effective option values, without origins; lists in the order of MG-REQ-0333), `inputs` (input name to the upstream
fingerprint, or to the version the caller gives, or `null`), `parameters` (`{}` in 0.2),
`engines` (name to version, as the caller gives) and `output_contract` (`null` until locked
outputs exist). Nothing else MAY enter either hash.

From phase 0.10 `code` is the declaration, without what changes no table (MG-REQ-0678), the code files and those of `includes`, each by its name; `config` and `parameters` are `{}`, `output_contract` is `null`, and
`inputs` are those of the declaration.

- Kind: behavior
- Verify: test `mg_req_0743_plan_id_and_fingerprint_inputs`
- Phase: 0.2
- Decision: 0026, 0201

### MG-REQ-0744 · Decisions, results and budget

1. MG-REQ-0744.1: The planner MUST receive the fingerprints of available results and
   `max_parallel` (default 4) from its caller; in 0.2 the CLI gives no results.
2. MG-REQ-0744.2: A step is `skip` with reason `result_available` when its fingerprint is
   available, otherwise `compute` with reason `no_result`.
3. MG-REQ-0744.3: Steps of the same depth (longest chain of selected upstream models) are cut,
   in name order, into groups of at most `max_parallel`; groups are numbered from 1 by depth
   and then by order, and `steps` is sorted by group and name.

- Kind: behavior
- Verify: test `mg_req_0744_decisions_results_and_groups`
- Phase: 0.2
- Decision: 0026

### MG-REQ-0745 · Stale upstream in the plan

For MG-REQ-0717, each model that is not selected, is upstream of a selected model and would be
`compute`, MUST appear in `stale_upstream` as `model` and `include`, the selector
`+<model>` of the first selected model downstream of it, in name order.

- Kind: behavior
- Verify: test `mg_req_0745_stale_upstream_listed`
- Phase: 0.2
- Decision: 0026

### MG-REQ-0746 · mergus plan

`mergus plan [<selection>]` MUST write the plan to `.mergus/plans/<plan_id>.json` under the
project root, leave an existing file with that name untouched, emit `plan_ready`, and execute
nothing. `.mergus/` holds local state and is never committed.

- Kind: behavior
- Verify: test `mg_req_0746_plan_command_writes_artifact`
- Phase: 0.2
- Decision: 0026

### MG-REQ-0747 · Execution fields of the plan

From phase 0.4 the `mergus_plan` contract MUST carry what execution applies without deciding
again (MG-REQ-0704), as minor version 1.1.0 of the contract (MG-REQ-0205):

1. MG-REQ-0747.1: per model, its `segments` (MG-REQ-0631) and their `boundaries`, each with
   its `transport` (`arrow` or `parquet`, MG-REQ-0679) and its `polars_level` with the reason
   (MG-REQ-0635; from phase 0.10 always `subprocess` and `not_available`);
2. MG-REQ-0747.2: per incremental model, the `periods` it recomputes (MG-REQ-0652);
3. MG-REQ-0747.3: the `gates` of stage 4 with their status (`pass`, `block` or
   `not_applicable` with the phase it is due in) and their errors (MG-REQ-0720, MG-REQ-0722);
4. MG-REQ-0747.4: the shapes, all new properties optional at their parent and closed
   (`additionalProperties: false`):
   - `step.refresh` keeps its single value `full`: adding a value would be a major change
     (MG-REQ-0204). An incremental step carries instead the new property
     `step.incremental`, `{mode}`, with `mode` `period` or `key` (MG-REQ-0652, MG-REQ-0653),
     required. When `incremental` is present, `refresh` describes nothing and readers use
     `incremental`;
   - `step.segments`: an array in execution order of `{index, engine, steps, polars_level,
     polars_reason}`; `index` an integer from 0; `engine` `duckdb` or `polars`; `steps` the
     model's step names in order; `polars_level` (`native`, `in_process` or `subprocess`) and
     `polars_reason` (`qualified`, `version_mismatch` or `not_available`) present only when
     `engine` is `polars`; `index`, `engine` and `steps` required;
   - `step.boundaries`: an array sorted by `from`, then `to`, of `{from, to, columns,
     transport}`, all required; `from` and `to` segment indexes; `columns` the names crossing,
     in their output order; `transport` `arrow` or `parquet`;
   - `step.periods`: present only when `incremental.mode` is `period`; an array sorted by `start` of
     `{start, end}`, both required, RFC 3339 timestamps in UTC; empty when nothing is
     recomputed;
   - top-level `gates`: an array in the order of the gate table of `run/gates.md`, of `{gate,
     status, phase, errors}`; `gate` the gate's name in that table; `gate` and `status`
     required; `phase`, a string such as `"0.5"`, present only when `status` is
     `not_applicable`; `errors` present only when `status` is `block`, each `{code, message,
     model, step, fix}` with `code` and `message` required.
5. MG-REQ-0747.5: from phase 0.10 `periods` are the parts that change (MG-REQ-0650), of a model whose `parts` have `every`; the mode `key` is not used.

- Kind: behavior
- Verify: test `mg_req_0747_plan_carries_execution_fields`
- Phase: 0.4
- Decision: 0051, 0201
