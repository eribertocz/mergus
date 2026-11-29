---
id: contracts-menura-inputs
title: Documents Mergus obtains from Menura and how it obtains them
crate: mergus-menura
phase: "0.5"
status: draft
depends_on: [contracts-overview, contracts-menura-catalog]
---

# Menura inputs

Mergus never links Menura code. It runs the Menura command-line program as an external
process and reads the documents it prints. The Ossie semantic model is opaque to Mergus.

| Document | Obtained by | Used for |
|---|---|---|
| Validation report | Menura `validate` (model + candidate catalog documents) | Schema gate and CAT-8 before publishing |
| `integrity_checks` | Menura `integrity-checks` (model + schema + load options + dialect) | Checks run before publishing, and the summaries to build (decision 0053) |

Menura never shipped `producer_requirements`; `integrity_checks` replaces it (decision 0053).

### MG-REQ-0299 · Pinned Menura release

Mergus MUST be pinned to exactly one Menura release, 1.1.1, and use only that release's
contracts and command-line interface:

1. MG-REQ-0299.1: the pin is written once, as the constant `MENURA_VERSION` of
   `mergus-contracts` (MG-REQ-0207), next to the program name `menura`.
2. MG-REQ-0299.2: the repository holds, under `vendor/menura/<version>/`, a byte-for-byte copy
   of the files that release publishes for its producers: the JSON Schemas of `catalog_schema`,
   `catalog_state`, `integrity_checks` and the validation report, its catalog and checks
   specifications (the CAT and CHK rules) and its command-line reference, with a file `SOURCE`
   that gives the URL and SHA-256 of each copied file. Exactly one `<version>` directory
   exists, and it equals the pin. Mergus never fetches a schema at run time.
3. MG-REQ-0299.3: Mergus runs the program `menura` found on `PATH`, read through the
   `Environment` port. Mergus does not install Menura. CI installs the pinned release from the
   URLs and SHA-256 recorded in `SOURCE`, and refuses a download whose sum differs.
4. MG-REQ-0299.4: before its first Menura command in a run, Mergus reads the program's version
   with the version command of the vendored reference. A missing program, or a version with
   another major version than the pin or older than the pin, fails before any data is written,
   with its own next free `MG-02xx` code, exit code 1, naming the version found and the pin.
5. MG-REQ-0299.5: every document a Menura command prints is validated against its vendored
   schema before use. A command that prints no document valid against its schema fails the run
   with its own next free `MG-02xx` code, exit code 1, naming the command and Menura's message.

- Kind: behavior
- Verify: test `mg_req_0299_menura_pinned_and_checked`
- Decision: 0053, 0057

### MG-REQ-0230 · Menura runs as an external process

Mergus MUST obtain every Menura document by running the Menura program as a child process
through the `Process` port. It MUST depend on the command and its inputs, not on flag
spelling, and MUST NOT import Menura crates.

1. MG-REQ-0230.1: Mergus uses these commands of the vendored reference (MG-REQ-0299.2) and no
   other: the version command (MG-REQ-0299.4); `validate`, given the Ossie model file
   (MG-REQ-0231) and the candidate `catalog_schema`, and `catalog_state` when one is published,
   which prints the validation report; `integrity-checks`, given the model, the
   `catalog_schema`, the load options and the DuckDB dialect, which prints `integrity_checks`.
2. MG-REQ-0230.2: the spelling of each command, its arguments and where it prints its document
   are taken from the vendored reference and written in one module of `mergus-menura`. When
   the reference gives no way to pass an input of MG-REQ-0230.1, that is a specification
   defect, not a choice of the implementer.

- Kind: behavior
- Verify: check `boundaries`
- Depends: MG-REQ-0299
- Decision: 0057

### MG-REQ-0231 · The semantic model is opaque

Mergus MUST NOT parse or interpret the Ossie model. It stores it as an immutable file
`ossie/<model_hash>.yaml` with pointer `ossie/latest`, and passes it to Menura.

- Kind: behavior
- Verify: check `no-ossie-parser`

### MG-REQ-0232 · Schema gate

Before committing data whose resulting `catalog_schema` differs from the published one,
Mergus MUST run Menura `validate` with the current model and the candidate schema, and MUST
block the publication if the report has any error or any warning `W0*` not present in the
report of the published schema (compared by code and location). A blocked publication changes
no data, schema or state, and the run ends with exit code 5.

- Kind: behavior
- Verify: test `mg_req_0232_schema_gate_blocks_new_errors_and_warnings`

### MG-REQ-0233 · Forcing a breaking schema change

Publishing despite the schema gate MUST require `--force-schema` with `--reason <text>`, and
MUST record the reason, the report and the identity in the journal.

- Kind: behavior
- Verify: test `mg_req_0233_forced_schema_change_is_recorded`
- Phase: 0.7
- Decision: 0057

### MG-REQ-0234 · Integrity checks pass on zero rows

Each integrity check MUST run with the pipeline identity and no row policies, and passes when
it returns zero rows. Returned rows are stored for diagnosis up to a configurable limit
(default 100 per check).

- Kind: behavior
- Verify: test `mg_req_0234_integrity_check_passes_on_zero_rows`

### MG-REQ-0235 · A check that cannot run is omitted, not failed

When an integrity check query errors or times out, Mergus MUST omit it from
`catalog_state`, raise an incident and publish the rest. `failed` is reserved for checks that
found violations.

1. MG-REQ-0235.1: until the incident contract of `ops/` exists (phase 0.7), the incident is a
   warning with its own next free `MG-02xx` code, whose catalog file gives exit code 0, naming
   the check, its relation and the cause (error or timeout). It is reported as a `diagnostic`
   event of severity `warning` and does not change the exit code, like MG-REQ-0428.4.

- Kind: behavior
- Verify: test `mg_req_0235_check_error_omitted_and_reported`
- Decision: 0057

### MG-REQ-0236 · Integrity checks are regenerated when stale

Mergus MUST regenerate `integrity_checks` when the model or the schema changes, detected by
`model_hash` and `schema_document_id`.

- Kind: behavior
- Verify: test `mg_req_0236_stale_integrity_checks_regenerated`

### MG-REQ-0237 · Summaries only from producer requirements

Mergus MUST build summary tables only from the checks of kind `summary` of `integrity_checks`,
one per summary the semantic model declares. The user does not write pipelines for summaries.

1. MG-REQ-0237.1: a summary is built only by its check's `build` {`sql`, `parameters`,
   `columns`}, never by `compile`; the result has exactly `build.columns`, in that order.
2. MG-REQ-0237.2: a parameter has a fixed `value` or a `binding`. Mergus binds `time_zone` to
   `UTC`, the same in the build and in its check, and `period_from` and `period_to` to an
   inclusive range of whole canonical periods at the grain of the base table's `partition_by`.

- Kind: behavior
- Verify: test `mg_req_0237_summaries_built_from_requirements_only`
- Decision: 0053, 0057

### MG-REQ-0238 · Summaries are read only by the executor

Summary tables MUST be readable only by the executor identity.

- Kind: behavior
- Verify: test `mg_req_0238_summary_tables_executor_only`
- Phase: 0.6
- Decision: 0057
