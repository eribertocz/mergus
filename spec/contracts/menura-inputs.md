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
| `menura.migration_report` | Menura `migrate` (model only) | The version check of MG-REQ-0299.4; the rest is ignored |
| `menura.validation_report` | Menura `validate` (model + candidate `catalog_schema`) | Schema gate and CAT-8 before publishing |
| `menura.integrity_checks` | Menura `integrity-checks` (model + schema + dialect) | Checks run before publishing, and the summaries to build (decision 0053) |

Menura never shipped `producer_requirements`; `integrity_checks` replaces it (decision 0053).
Menura is licensed Apache-2.0 and publishes no prebuilt binaries: its release assets are its
JSON Schemas and a compatibility matrix (decision 0058).

### MG-REQ-0299 · Pinned Menura release

Mergus MUST be pinned to one Menura release, 1.3.0 until phase 0.9 and 1.7.0 from phase 0.10,
and use only that release's contracts and command-line interface. How it finds the program and
reads newer releases from phase 0.10 is MG-REQ-0221 and MG-REQ-0222:

1. MG-REQ-0299.1: the pin is written once, as the constant `MENURA_VERSION` of
   `mergus-contracts` (MG-REQ-0207), next to the program name `menura`.
2. MG-REQ-0299.2: the repository holds, under `vendor/menura/<version>/`, a byte-for-byte copy
   of the schemas Mergus reads: `catalog-schema.schema.json`, `catalog-state.schema.json`,
   `integrity-checks.schema.json`, `compile-error.schema.json` (the schema of the validation
   report) and `migration-report.schema.json`, each taken from `spec/contracts/schemas/<name>`
   of the tag `v<version>` of the Git repository `https://github.com/eribertocz/menura`. Menura
   attaches those same files, unchanged, as the release assets of that tag. It also holds
   Menura's `LICENSE` of the same tag, as `vendor/menura/<version>/LICENSE`, and a file `SOURCE`
   that gives the repository URL, the tag, the commit it points to, and for each copied file its
   path in the tag and its SHA-256, computed from the copied bytes. Exactly one `<version>`
   directory exists, and it equals the pin. Mergus never fetches a schema at run time.
3. MG-REQ-0299.3: Mergus runs the program `menura` found on `PATH`, read through the
   `Environment` port. Mergus does not install Menura. Menura has no prebuilt binaries: CI, and
   users, install the pinned release from its source with
   `cargo install --locked --git https://github.com/eribertocz/menura --tag v<version> menura-cli`
   (crate `menura-cli`, binary `menura`). The newer release of MG-REQ-0217.2 is installed the
   same way, with its own tag.
4. MG-REQ-0299.4: Menura has no version command. Once per run, before any data is written,
   Mergus runs `migrate` (MG-REQ-0230.1) on the project's model and reads the program's
   version from `producer.compiler_version` of the `menura.migration_report` it prints; it
   ignores the rest of the report and never uses the migrated model. The validation report and
   `integrity_checks` carry no `producer`. A missing program, or a version with another major
   version than the pin or older than the pin, fails the run before any data is written, with
   its own next free `MG-02xx` code, exit code 1, naming the version found and the pin. The
   message of a missing program also gives the install command of MG-REQ-0299.3. A model that
   `migrate` cannot read gives a compile error, handled by MG-REQ-0299.5.
5. MG-REQ-0299.5: every document a Menura command prints is validated against its vendored
   schema before use, and its `contract` MUST be the one that command prints:
   `menura.migration_report` for `migrate`, `menura.validation_report` for `validate`
   and `menura.integrity_checks` for `integrity-checks`. A command that prints no such
   document, such as one that prints a compile error or exits with status 2, fails the run
   with its own next free `MG-02xx` code, exit code 1, naming the command and Menura's message:
   the `message` of each entry of the compile error's `errors`, or the standard error of
   status 2.
6. MG-REQ-0299.6: Menura writes its document as JSON on standard output and exits with 0 for a
   document without errors, 1 for a validation report with errors or a compile error, and 2
   when the command cannot run. Mergus reads standard output for status 0 and 1; a validation
   report with errors is a result of the schema gate (MG-REQ-0232), not a failed command.

- Kind: behavior
- Verify: test `mg_req_0299_menura_pinned_and_checked`
- Decision: 0053, 0057, 0058, 0062, 0074

### MG-REQ-0230 · Menura runs as an external process

Mergus MUST obtain every Menura document by running the Menura program as a child process
through the `Process` port. It MUST keep the spelling of the commands in one place and MUST
NOT import Menura crates.

1. MG-REQ-0230.1: Mergus uses these commands of the pinned release and no other:
   `migrate`, given the Ossie model file (MG-REQ-0231) alone, which prints
   `menura.migration_report` (MG-REQ-0299.4); `validate`, given the model and the
   candidate `catalog_schema`, which prints the validation report; `integrity-checks`, given
   the model, the `catalog_schema` and the DuckDB dialect, which prints `integrity_checks`.
   `validate` takes no `catalog_state`: only Menura `compile`, `explain` and `describe` do.
2. MG-REQ-0230.2: the commands are spelled as below, flags in the form `--flag <value>`, and
   written in one module of `mergus-menura`:
   `menura migrate --model <path>`,
   `menura validate --model <path> --catalog-schema <path>` and
   `menura integrity-checks --model <path> --catalog-schema <path> --dialect duckdb`.
3. MG-REQ-0230.3: Mergus passes no `--load-options`, so every load option takes Menura's
   default: `ossie_format` `release`, `namespace` `menura`, `grant_authenticated_to_all`
   `false`, `data_source` the `origin` of the `catalog_schema`, and no `model_name`. So Mergus
   supports one semantic model per model document: a document with more than one does not
   load in `validate` (Menura `E0B-07`), and a model that does not load fails the schema gate
   (MG-REQ-0232). `migrate` ignores `model_name` and reads such a document.

- Kind: behavior
- Verify: check `boundaries`
- Depends: MG-REQ-0299
- Decision: 0057, 0058

### MG-REQ-0231 · The semantic model is opaque

Mergus MUST NOT parse or interpret the Ossie model. It stores it as an immutable file
`ossie/<model_hash>.yaml` with pointer `ossie/latest`, and passes it to Menura.

- Kind: behavior
- Verify: review `no-ossie-parser`

### MG-REQ-0232 · Schema gate

Before committing data whose resulting `catalog_schema` differs from the published one,
Mergus MUST run Menura `validate` with the current model and the candidate schema, and MUST
block the publication if the report has any error or any warning `W0*` not present in the
report of the published schema (compared by code and location). A blocked publication changes
no data, schema or state, and the run ends with exit code 5.

1. MG-REQ-0232.1: a blocked gate reports one error per Menura error and per new `W0*` warning,
   each with the code `MG-0209`, exit code 5, not retryable, naming Menura's code, location and
   message.
2. MG-REQ-0232.2: with no published schema, the comparison is against an empty report: every
   `W0*` warning is new and blocks.

- Kind: behavior
- Verify: test `mg_req_0232_schema_gate_blocks_new_errors_and_warnings`

### MG-REQ-0233 · Forcing a breaking schema change

Publishing despite the schema gate MUST require `--force-schema` with `--reason <text>`, and
MUST record the reason, the report and the identity in the journal:

1. MG-REQ-0233.1: only `mergus run` takes the two options. `--force-schema` without
   `--reason`, `--reason` without `--force-schema`, and a reason that is empty, only white
   space or longer than 500 characters are an invalid command line, `MG-1301` (MG-REQ-0297);
2. MG-REQ-0233.2: with both options, a schema gate that MG-REQ-0232 would block does not block.
   Each finding of MG-REQ-0232.1 is emitted as a `diagnostic` warning `MG-0209` instead of an
   error, followed by one warning `MG-0214` whose message holds the reason, and the run goes
   on to publish; its exit code is the one of the rest of the run;
3. MG-REQ-0233.3: the options bypass nothing else: a failed Menura `validate` command, the
   quality gates and every other gate still stop the run. With no finding to force, they
   change nothing and no `MG-0214` is emitted;
4. MG-REQ-0233.4: the record is the run's journal (MG-REQ-1102): the `MG-0209` warnings are the
   report, `MG-0214` holds the reason, and the identity is the `actor` of MG-REQ-1108 on the
   run's events.

- Kind: behavior
- Verify: test `mg_req_0233_forced_schema_change_is_recorded`
- Phase: 0.7
- Depends: MG-REQ-1102, MG-REQ-1108
- Decision: 0057, 0092

### MG-REQ-0234 · Integrity checks pass on zero rows

Each integrity check MUST run with the pipeline identity and no row policies, and passes when
it returns zero rows. Returned rows are stored for diagnosis up to a configurable limit
(default 100 per check).

1. MG-REQ-0234.1: each parameter of a check is bound by `position`: a `value` unchanged, and a
   `time_zone` slot to `UTC` (Menura CHK-7.3), as for summaries (MG-REQ-0237.2).
2. MG-REQ-0234.2: until the ops zone exists (phase 0.7), Mergus keeps no returned row and
   reports no row value, because rows can hold `pii` values and the log API carries metadata
   only (MG-REQ-1103). It reports the number of rows a check returns as `failing_rows` of that
   check's `quality_result` event. From phase 0.7, the returned rows are stored like the
   failing-row sample of MG-REQ-0815, in the ops zone, with the same limit, its default and
   pseudonymized `pii` columns.
3. MG-REQ-0234.3: a check runs on a session where each name in its `sources`, the logical
   `name` of a manifest table (MG-REQ-0219.1), resolves to the version of that table that the
   manifest being built pins (MG-REQ-0249), as the executor reads it (`contracts/consumers.md`).
   Mergus changes no SQL and no parameter of the check.
4. MG-REQ-0234.4: from phase 0.10 it is run before the commit (MG-REQ-0906.1): a name resolves to the candidate of that table, or to the version in force of one that the run does not write.

- Kind: behavior
- Verify: test `mg_req_0234_integrity_check_passes_on_zero_rows`
- Decision: 0058, 0059, 0201

### MG-REQ-0235 · A check that cannot run is omitted, not failed

When an integrity check query errors or times out, Mergus MUST omit it from
`catalog_state`, raise an incident and publish the rest. `failed` is reserved for checks that
found violations.

1. MG-REQ-0235.1: until the incident contract of `ops/` exists (phase 0.7), the incident is a
   warning with its own next free `MG-02xx` code, whose catalog file gives exit code 0, naming
   the check, its relation and the cause (error or timeout). It is reported as a `diagnostic`
   event of severity `warning` and does not change the exit code, like MG-REQ-0428.4.
2. MG-REQ-0235.2: until run time limits exist (MG-REQ-0739, phase 0.8), a check that runs
   longer than 10 minutes is cancelled and has timed out.

- Kind: behavior
- Verify: test `mg_req_0235_check_error_omitted_and_reported`
- Decision: 0057

### MG-REQ-0236 · Integrity checks are regenerated when stale

Mergus MUST regenerate `integrity_checks` when the model or the schema changes, detected by
`model_hash` and `schema_document_id`.

1. MG-REQ-0236.1: a generated `integrity_checks` document is stored, never overwritten, at
   `integrity_checks/<model_hash>/<encoded origin>/<encoded snapshot>.json` under the catalog
   root (MG-REQ-0245.1), where origin and snapshot are those of the `schema_document_id` it was
   generated for, encoded as in MG-REQ-0245.3. It is stale when no document exists at the path
   of the current `model_hash` and `schema_document_id`.

- Kind: behavior
- Verify: test `mg_req_0236_stale_integrity_checks_regenerated`

### MG-REQ-0237 · Summaries only from producer requirements

Mergus MUST build summary tables only from the checks of kind `summary` of `integrity_checks`,
one per summary the semantic model declares. The user does not write pipelines for summaries.

1. MG-REQ-0237.1: a summary is built only by its check's `build` {`sql`, `parameters`,
   `columns`}, never by `compile`; the result has exactly `build.columns`, in that order.
2. MG-REQ-0237.2: a parameter has a fixed `value` or a `binding`. Mergus binds `time_zone` to
   `UTC`, the same in the build and in its check, and reports it as `aggregate_build.time_zone`
   (CAT-7.1.7). It binds `period_from` and `period_to` to an inclusive range of whole canonical
   periods at the grain of the periods (MG-REQ-0218.3, MG-REQ-0218.4) of the check's `base` relation, the same in the
   build and in its check, that covers whole periods of the check's `coverage_grain` (CHK-5.6,
   CHK-7.4). A `summary` check without `coverage_grain` or `base`, which a contract version
   before 1.5.0 allows, fails the run with its own `MG-02xx` code, exit code 1, naming the
   summary; Mergus never infers either. As for every "own code" of this specification, the
   code is the next number its catalog file (`crates/mergus-cli/errors/`) does not use yet, and
   the message names the check's `check_id`, the summary (`target`) and the missing member.
3. MG-REQ-0237.3: until this rule's phase, Mergus builds no summary, runs no check of kind
   `summary`, and writes no `aggregate_build`. A relation that the model declares as a summary
   is not published. From this rule's phase, clauses .4 to .10 replace that behavior; there is
   no setting that keeps it.
4. MG-REQ-0237.4: let B be the check's `base`, g the grain of B's `partitions` in the
   `catalog_state` being built, and G the check's `coverage_grain`. The range is rebuilt whole:
   `period_from` is the first period at g of the earliest period at G that contains a period
   listed in B's `partitions`, and `period_to` the last period at g of the latest such period at
   G, both in the canonical form of g (CAT-5.1, such as `2026-01` for `month` or `2026-01-15`
   for `day`). A summary is built when its publication writes B (MG-REQ-0142.1), when its
   `definition_hash` differs from the `definition_hash` of the summary's `aggregate_build` in the
   previous `catalog_state`, or when that state has none. Otherwise its manifest entry and its
   `aggregate_build` are carried over unchanged, and neither its build nor its check runs.
5. MG-REQ-0237.5: when B has no `partitions`, or G does not derive from g by exact grouping
   (Menura SUM-3.4: `day` to every grain, `week` to `week`, `month` to `month`, `quarter` and
   `year`, `quarter` to `quarter` and `year`, `year` to `year`), the run fails in step 4 of
   MG-REQ-0901, before any summary is committed, with its own `MG-02xx` code, exit code 1,
   naming the summary, B, g and G. The failures of .2 and of this clause stop the publication
   there: the pointer does not move, and what was written is undone (MG-REQ-0906). B has
   `partitions` exactly when its model has periods. When B
   lists no period, the summary is written with no rows, its check does not run, and it is
   omitted from `catalog_state`.
6. MG-REQ-0237.6: in step 4 of MG-REQ-0901 Mergus runs each build query on a session where
   every name of the check's `sources` resolves as in MG-REQ-0234.3, writes the result with
   `replace` to the summary's gold table, and commits every summary of the publication in one
   DuckLake snapshot (MG-REQ-0258.2). Then it runs each summary's check on that snapshot,
   with the same bindings as its build.
7. MG-REQ-0237.7: the summary's gold table is a manifest table like a model's: its logical
   `name` is the entry of the check's `sources` that is not B (MG-REQ-0219.1); its physical
   table is named by the same rule as a gold model's physical table, from that logical name; its
   level is that of B; its `quality` has `status` `passed` and no test; its `health` and
   `freshness` are those of B. Until phase 0.10 the pending record of MG-REQ-0902.2 lists it. The schema gate of
   step 1 sees no summary relation. The `catalog_schema` written in step 6 lists each
   summary's relation with the columns of `build.columns`, in that order, typed as the
   committed table holds them, like a model's.
8. MG-REQ-0237.8: the relation of a built summary carries `aggregate_build`: `definition_hash`
   and `integrity_check.definition_hash` are the check's `definition_hash` (CAT-7.1.3);
   `coverage` {`from`, `to`} is the earliest and the latest period at G of clause .4, in the
   canonical form of G; `built_from` and `integrity_check.verified` both list every period of
   B's `partitions`, with its version, as that state lists them; `integrity_check.status` is
   `passed` when the check returned zero rows and `failed` otherwise; `time_zone` is `UTC`.
   With `strict_integrity`, a `failed` summary check blocks the publication as MG-REQ-0805.1
   states, after step 4.
9. MG-REQ-0237.9: a build or a summary check that does not run to completion (an error or a
   timeout, MG-REQ-0235.2) is reported as MG-REQ-0235.1 states, with the build or the check
   named, and the summary is omitted from `catalog_state`. A build that does not complete
   writes nothing: the summary's manifest entry is the previous manifest's, unchanged, or absent
   when there is none. A check that does not complete leaves the summary's new entry in the
   manifest.
10. MG-REQ-0237.10: a summary omitted from `catalog_state` under clauses .5 or .9 counts for
   MG-REQ-0219 as a withdrawn relation (MG-REQ-0219.3): the check of MG-REQ-0219 accepts it
   missing from the state and fails if it is listed. Nothing else changes: its manifest entry is
   the one clause .9 gives.
11. MG-REQ-0237.11: from phase 0.10 the summaries are built and checked as candidates, before the commit, and written in the transaction of MG-REQ-0906 with the tables that they come from.

- Kind: behavior
- Verify: test `mg_req_0237_summaries_built_from_requirements_only`
- Phase: 0.6
- Decision: 0053, 0057, 0058, 0062, 0063, 0074, 0088, 0201

### MG-REQ-0238 · Summaries are read only by the executor

Summary tables MUST be readable only by the executor identity.

- Kind: behavior
- Verify: test `mg_req_0238_summary_tables_executor_only`
- Phase: 0.13
- Decision: 0057, 0092
