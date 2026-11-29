# 0058 · Menura pin moves to 1.2.0, and the bridge follows the real release

- Status: accepted
- Date: 2026-11-29
- Amends: 0057 (Menura, D1)
- Context for: phase 0.5 (`contracts/menura-inputs.md`, `contracts/menura-catalog.md`)

## Context
Decision 0057 wrote the Menura bridge without access to Menura. Its repository and releases
show five differences:

- Releases v1.0.0, v1.1.0, v1.1.1 and v1.2.0 exist, all marked prerelease. v1.2.0 is a
  compatible minor release: integrity checks 1.4.0, catalog state 1.2.0, model description
  1.3.0, model dependencies 1.1.0; earlier minor versions are still accepted. 1.1.1 predates
  the executor contract.
- Release assets are the 12 JSON Schemas and the compatibility matrix only. The CAT and CHK
  specifications and a CLI reference are not published as assets.
- There are no prebuilt binaries. The CLI is the crate `menura-cli`, binary `menura`.
- There is no version command; `--help` is the only flag. Exit statuses are 0, 1 (a report with
  errors or a compile error) and 2 (cannot run). Only some documents carry a `producer`; the
  validation report and `integrity_checks` do not, and the migration report of `migrate`, which
  reads only the model, does.
- `validate` takes no catalog state, and every command takes optional load options.

Menura is licensed Apache-2.0, so its schemas may be vendored with its license.

## Decision
1. The pin moves from 1.1.1 to 1.2.0 (MG-REQ-0299). It is compatible and carries the executor
   contract and the validity extension that MG-REQ-0663 needs.
2. `vendor/menura/1.2.0/` holds the five schemas Mergus reads (catalog schema, catalog state,
   integrity checks, validation report, migration report), copied from the release assets,
   and Menura's `LICENSE`. `SOURCE` gives each file's URL and SHA-256, the asset `digest`
   GitHub gives (MG-REQ-0299.2). The CAT/CHK texts and the CLI reference are not vendored; the
   command spelling is written in Mergus's specification instead (MG-REQ-0230.2).
3. CI and users install Menura with `cargo install --locked --git … --tag v1.2.0 menura-cli`.
   Mergus still finds `menura` on `PATH` and never installs it. CI no longer downloads a binary
   by URL and SHA-256 (MG-REQ-0299.3).
4. The version is read from `producer.compiler_version` of the migration report that
   `menura migrate` prints for the project's model, with the same accept rule: same major
   version, not older than the pin. `migrate` needs no catalog file, so the check runs once,
   before any data is written, as decision 0057 intended. The rest of the report is ignored
   (MG-REQ-0299.4). `dependencies` would need a catalog schema, which a first run lacks, and
   Mergus does not use it.
5. A command that prints a compile error, or exits with 2, fails the run; a validation report
   with errors is a schema-gate result (MG-REQ-0299.5, MG-REQ-0299.6).
6. `validate` is given only the model and the candidate schema. Mergus passes no load options,
   so all take their defaults (MG-REQ-0230.1, MG-REQ-0230.3).
7. Contract names are listed exactly (MG-REQ-0217.1). Each `time_zone` slot of any check is
   bound to `UTC` (MG-REQ-0234.1), and the summary bindings and guarantees follow CHK-5.6,
   CHK-7.4 and CAT-7.1.6 to CAT-7.1.9 of 1.2.0 (MG-REQ-0237.2, MG-REQ-0212.1).

## Consequences
- The issue that vendors Menura copies the 1.2.0 assets, the `LICENSE` and the digests.
- Mergus 0.5 supports one semantic model per model document. A document with several does not
  load, since no `model_name` is passed, and a model that does not load fails the schema gate.
  Supporting several needs a new rule.
