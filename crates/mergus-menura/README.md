# mergus-menura

Bridge to Menura contracts.

## What it does

- Holds the pin: Mergus uses one Menura release, `MENURA_VERSION` (1.3.0) of
  `mergus-contracts`, and the program `menura` (MG-REQ-0299.1).
- Embeds the schemas of that release, vendored byte for byte under
  `vendor/menura/1.3.0/` with Menura's `LICENSE` and a `SOURCE` file giving the tag, its
  commit and the SHA-256 of each copied file (MG-REQ-0299.2). No schema is fetched at run time.
- Runs `menura` found on the `PATH` read through the `Environment` port, as a child process
  through the `Process` port; the commands are spelled in one module, `command.rs`
  (MG-REQ-0230).
- Probes the program's version with `menura migrate --model <path>`: the version is
  `producer.compiler_version` of the migration report, accepted with the pin's major version
  and not older than the pin (MG-REQ-0299.4). A missing program or another version fails with
  `MG-0206`; the message of a missing program gives the install command.
- Runs `menura validate --model <path> --catalog-schema <path>` and reads its report; gives
  what blocks the schema gate: every error and every `W0*` warning that the report of the
  published schema lacks with the same code and location (MG-REQ-0232).
- Runs `menura integrity-checks --model <path> --catalog-schema <path> --dialect duckdb`,
  unless the document it is given was generated for the same `model_hash` and
  `schema_document_id` (MG-REQ-0236). No `--load-options` is passed (MG-REQ-0230.3).
- Reads the checks of `integrity_checks` and binds the parameters of a check by `position`:
  a `value` unchanged and `time_zone` to `UTC` (MG-REQ-0234.1). A period binding, which only
  a summary has, is refused: no summary is built before phase 0.6 (MG-REQ-0237.3).
- Checks every document Menura prints against its vendored schema and its contract. A compile
  error, status 2, or no valid document fails with `MG-0207`, naming the command and Menura's
  message; a validation report with errors at status 1 is returned as a result
  (MG-REQ-0299.5, MG-REQ-0299.6).

## What it does not

- It never imports Menura crates and never installs Menura (MG-REQ-0299.3).
- It does not store `integrity_checks`, run them or build summaries: it reads their checks
  (`IntegrityChecks::checks`) and binds their parameters (`bind`), and `mergus-runtime` runs
  them. Nothing calls the version probe from `mergus run` yet.
- It does not emit `catalog_schema` or `catalog_state`.
