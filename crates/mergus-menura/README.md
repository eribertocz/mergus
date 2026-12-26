# mergus-menura

Bridge to Menura contracts.

## What it does

- Holds the pin: Mergus uses one Menura release, `MENURA_VERSION` (1.7.0) of
  `mergus-contracts`, and the program `menura` (MG-REQ-0299.1).
- Embeds the schemas of that release, vendored byte for byte under
  `vendor/menura/1.7.0/` with Menura's `LICENSE` and a `SOURCE` file giving the tag, its
  commit and the SHA-256 of each copied file (MG-REQ-0299.2). No schema is fetched at run time.
- Finds the program (`Finder`): the one `MERGUS_MENURA` names, else the `menura` of `PATH` when it
  is accepted, else the archive of the pinned release, downloaded once into the cache and checked
  against the SHA-256 Mergus holds (MG-REQ-0221).
- Runs it as a child process through the `Process` port, with no secret in its environment
  (MG-REQ-1067); the commands are spelled in one module, `command.rs`
  (MG-REQ-0230).
- Probes the program's version with `menura migrate --model <path>`: the version is
  `producer.compiler_version` of the migration report, accepted with the pin's major version
  and not older than the pin (MG-REQ-0299.4). The program
  `MERGUS_MENURA` names fails with `MG-0206` when it is missing or of another version.
- Runs `menura validate --model <path> --catalog-schema <path>` and reads its report; gives
  what blocks the schema gate: every error and every `W0*` warning that the report of the
  published schema lacks with the same code and location (MG-REQ-0232).
- Runs `menura integrity-checks --model <path> --catalog-schema <path> --dialect duckdb`,
  unless the document it is given was generated for the same `model_hash` and
  `schema_document_id` (MG-REQ-0236). No `--load-options` is passed (MG-REQ-0230.3).
- Reads the checks of `integrity_checks` and binds the parameters of a check by `position`:
  a `value` unchanged and `time_zone` to `UTC` (MG-REQ-0234.1). A period binding, which only
  a summary has, is refused: no summary is built before phase 0.6 (MG-REQ-0237.3).
- Checks every document Menura prints against its vendored schema and its contract, ignoring the
  members the schema does not know, of a newer Menura (MG-REQ-0222). A compile
  error, status 2, or no valid document fails with `MG-0207`, naming the command and Menura's
  message; a validation report with errors at status 1 is returned as a result
  (MG-REQ-0299.5, MG-REQ-0299.6).

## What it does not

- It never imports Menura crates and never builds Menura.
- It does not store `integrity_checks`, run them or build summaries: it reads their checks
  (`IntegrityChecks::checks`) and binds their parameters (`bind`), and `mergus-publish` runs
  them.
- It does not emit `catalog_schema` or `catalog_state`.
