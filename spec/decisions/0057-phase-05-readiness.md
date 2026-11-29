# 0057 · Phase 0.5 readiness: manifest identity, the Menura bridge, rules moved to their phases

- Status: accepted
- Date: 2026-11-29
- Answers: the spec-defects D1, D2 and D3 found while planning the phase 0.5 issues

## Context
Planning phase 0.5 found three gaps. The manifest had no root, path encoding, identifier
format or hashed bytes (D2). The Menura bridge named no pinned version, no program, no
commands and no schemas (D1). Eleven rules depended on tables, identities, the journal or an
executor input that later phases bring (D3).

## Decision
1. **Manifest (D2).**
   - The catalog root is `catalog/` under the environment's gold `location`. Until environments
     exist the environment is `prod`, as for events (MG-REQ-0296.5) (MG-REQ-0245.1).
   - Paths percent-encode every byte outside letters, digits, `-` and `_` (MG-REQ-0245.3).
   - The contract is `mergus_manifest`, like every Mergus contract and its schema folder.
     The text `mergus.manifest` was a typo (MG-REQ-0253.5).
   - `manifest_id` is 32 lowercase hex characters from the `Random` port, like `run_id`. It is
     not `run_id`, because a level C publication writes two manifests in one run (MG-REQ-0913).
   - `hash` is `sha256:<hex>` over the canonical JSON without `hash`. `previous_hash` is null
     for the first manifest, and the file is the canonical JSON (MG-REQ-0250).
   - `origin` is `<engine>:<environment>` (MG-REQ-0211.1).
2. **Menura (D1).**
   - Mergus is pinned to Menura 1.1.1, the release decision 0053 is based on. That release is
     past the `menura.*` rename, so only `menura.*` names are emitted (MG-REQ-0217.1), and
     `catalog_state` is always emitted.
   - The CI matrix covers the pin and the newest 1.x release (MG-REQ-0217.2).
   - Menura's schemas, CAT and CHK rules and CLI reference are vendored under
     `vendor/menura/<version>/` and do not go under `schemas/`. That folder is only for the
     contracts Mergus owns, and their generator refuses foreign keywords. Mergus never fetches a
     schema, and it finds `menura` on `PATH`. CI installs the pin by URL and SHA-256, like the
     ADBC drivers (MG-REQ-0299).
   - The three commands are named with their inputs and outputs. Their spelling comes from the
     vendored reference (MG-REQ-0230).
   - "Declared NOT NULL" means a blocking `not_null` test (MG-REQ-0216.1). A locked output
     contract may count too once MG-REQ-0802 is due.
   - MG-REQ-0237 is rewritten around `integrity_checks`, as decision 0053 required, and binds
     `time_zone` to `UTC`.
3. **Incidents before `ops.incidents`.**
   - MG-REQ-0235 and MG-REQ-0912 follow the precedent of MG-REQ-0428.4. The incident is a typed
     warning, exit code 0, reported as a `diagnostic` event of severity `warning`, until the
     incident contract of phase 0.7 replaces it (MG-REQ-0235.1, MG-REQ-0912.1).
4. **Rules moved (D3).**
   - To 0.6, identities: MG-REQ-0141 (INV-02) and MG-REQ-0238. In 0.5, INV-02 is held by
     MG-REQ-0502, under which only publication writes gold.
   - To 0.7, journal and ops tables: MG-REQ-0233, so 0.5 has no `--force-schema` and the
     schema gate only blocks. Also MG-REQ-0813, 0815 and 0818, the ops tables, and MG-REQ-0817,
     whose run history is the journal and whose thresholds are specified with it.
   - To 0.8, with its writer `contract lock` (MG-REQ-0356): MG-REQ-0802, whose file format and
     diff are specified there. `output = "locked"` stays a known key (MG-REQ-0366) and is not
     enforced before 0.8.
   - To 0.9, with the compatibility manifest of executors and levels that `distribution/`
     brings: MG-REQ-0523 and MG-REQ-0524. They need an input that says what the executor can
     pin and whether it runs concurrently. That input comes from the executor specification,
     which is not scheduled.
   - To 1.2, when `[gold]` first accepts stores other than DuckLake: MG-REQ-0914. Until then
     `[gold]` accepts only the DuckLake profiles, so an OLTP gold cannot be configured.

## Consequences
- The contracts range 0200–0299 is now full: MG-REQ-0299 is its last ID.
- An implementation issue copies the vendored Menura files and the `SOURCE` sums before the
  bridge issues start.
- MG-REQ-0523 and 0524 move again if the executor specification is not ready by 0.9.
