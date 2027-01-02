# mergus-publish

Stage 6: judge the candidates and publish gold, catalog and manifest.

## What it does

- Runs the tests of the candidates in step 1 of stage 6 with `test_candidates`, before the
  commit to gold (MG-REQ-0811): one query per table, then up to three keys of each failing check of
  rows, each result given to the caller as a `quality_result`. A failing check stops `publish` with
  `MG-0660` (exit code 2) and the rule of Pauta that it breaks, naming the check, the model, the
  failing and total rows, the example keys and the manifest that stays visible (MG-REQ-0803,
  MG-REQ-0816); one that only warns publishes, and the table's `quality` entry is `warned` with its
  counts. The keys of a table with personal data are never shown.
- Sets each table's `quality` (MG-REQ-0819): its own counts, kept from the previous manifest
  when not recomputed, and `warned` while it or a gold table upstream through
  `Stage6::lineage`, of any layer, warns; otherwise `passed`.
- Checks the schema gate of stage 4 with `schema_gate` (MG-REQ-0232): a candidate
  `catalog_schema` that differs from the published one is validated by Menura `validate`
  with the current model, through `mergus-menura`; every error, and every `W0*` warning the
  report of the published schema lacks with the same code and location, is an `MG-0209`
  error of the gate (exit code 5). With nothing published, every `W0*` warning is new.
- Runs Menura's integrity checks with `run_checks`, every check whose kind is not `summary`,
  on a session where `pin_sources` makes each source name read the version the manifest
  being built pins, with the check's SQL unchanged and each parameter bound by `position`
  (`time_zone` to `UTC`). A check passes on zero rows; only the number of rows it returns is
  reported, as `failing_rows` of its `quality_result`, and no row is kept (MG-REQ-0234). A
  check whose query errors, or runs past `CHECK_TIME_LIMIT` (10 minutes) and is cancelled, is
  omitted from the results `catalog_state` lists and reported as an `MG-0210` warning (exit
  code 0) naming the check, its relation and the cause; the rest still run (MG-REQ-0235).
  With `Stage6::strict_integrity`, from `strict_integrity` of `project.toml`, a check that
  returned rows stops `publish` before the transaction with `MG-0805` (exit code 2), naming each
  failed check, its relation and its row count; an omitted check never blocks (MG-REQ-0805).
- Asserts INV-01 before the manifest is written: the manifest has one entry per table of the
  plan, and every table and catalog read at a version is read at the version of the
  transaction. A violation stops `publish` with `PublishError::Invariant`, `MG-1304`, an internal
  error, and nothing is published (MG-REQ-0140). The invariants of publication run under the
  simulator in `tests/invariants/` (MG-REQ-0140, MG-REQ-0706, MG-REQ-0147, MG-REQ-0144,
  MG-REQ-0525).
- Publishes a run with `publish_run` (MG-REQ-0719), or its documents and tables with `publish`:
  the tests, the summaries and the checks on the candidates, one transaction that only copies, then
  the documents, the manifest and the pointer, so a run publishes every table or none
  (MG-REQ-0901, MG-REQ-0906).
- Ends with `finish_left` a publication that stopped between its commit and its pointer: the
  version of the store holds its documents (MG-REQ-0906.4).
- Holds the publisher lease of an environment with `acquire`: renewed while the run lives,
  checked at the pointer, and taken over only when its holder is dead (MG-REQ-0734).
- Judges the freshness of each gold table with `judge` (MG-REQ-0731) and stores it in the
  manifest.
- Reads the current manifest of an environment with `current_manifest` (MG-REQ-1229), and walks
  the chain of its manifests with `manifest_chain` (MG-REQ-1054.3).
- Labels the columns that carry PII with `ProjectPii`, by lineage and by detection
  (MG-REQ-1035).
- Keeps every version the manifests of the rollback window reference with `expire_gold`
  (MG-REQ-0904).

## What it does not

- It computes nothing: it reads the candidates `mergus-cycle` leaves in the work zone, whose
  layout, `CANDIDATES`, `RESULT` and `RUNS`, is defined here.
- It does not write the catalog documents or move the pointer itself: `mergus-catalog` does.
- It does not open incidents, notify or emit events: the caller gets each quality output
  through its `QualityRecorder`.
- It does not publish to a `cloud` gold (MG-REQ-0719.6).
