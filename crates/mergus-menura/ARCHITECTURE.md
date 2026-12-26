# mergus-menura architecture

## Main types

| Type | Role |
|---|---|
| `Menura` | The program, reached through the `Process` and `Environment` ports given by the caller |
| `Menura::probe_version` | Runs `migrate` and checks the version against the pin (MG-REQ-0299.4) |
| `Menura::validate` | Runs `validate` and returns its `ValidationReport` (MG-REQ-0232) |
| `ValidationReport::blocking` | The errors and new `W0*` warnings that block the schema gate |
| `Menura::integrity_checks` | Keeps `IntegrityChecks` for the same model and schema, else regenerates (MG-REQ-0236) |
| `IntegrityChecks::checks` | The `Check`s of the document, with their `Parameter`s and a summary's `Build` |
| `bind` | Binds parameters by position: a value unchanged, `time_zone` to `UTC` (MG-REQ-0234.1); a period binding is refused (MG-REQ-0237.3) |
| `Document` | A document Menura prints: migration report, validation report, integrity checks |
| `read_output` | Reads a command's output: status, vendored schema, contract (MG-REQ-0299.5, .6) |
| `Finder::find` | Finds the Menura of a project, or downloads and verifies it (MG-REQ-0221) |
| `Found` | The program, its version, its `Origin` and what to tell the person |
| `Archive` | The archive of the pinned release for this platform, with its SHA-256 |
| `MenuraError` | `Missing` and `Version` (`MG-0206`), `Command` (`MG-0207`), `NotFound` (`MG-0215`), `Differs` (`MG-0216`), `NotKept` (`MG-0217`) |

## Data flow

1. A command calls `Finder::find` before the run writes anything. It tries `MERGUS_MENURA`, then
   `PATH`, then `menura/<version>/` of the cache, which it fills with the verified archive of the
   pin, and asks each program its version with `Menura::probe_version`. The program it gives is
   the one `Menura::at` runs from then on.
2. `command.rs`, the one module that spells Menura's commands, runs
   `menura migrate --model <path>` with the variables of `passed_variables` alone
   (MG-REQ-1067). A program that
   is not found is `MenuraError::Missing`.
3. `read_output` accepts standard output for status 0, and for status 1 only a validation
   report. The document must match the vendored schema, but for the members the schema does not
   know, which are ignored (MG-REQ-0222), and carry the command's contract. A
   compile error at status 1 gives its messages, any other status its standard error, both as
   `MenuraError::Command`.
4. `validate` reads the report into `Finding`s; `integrity_checks` keeps the document with the
   `model_hash` and `schema_document_id` the caller gave.
5. `IntegrityChecks::checks` reads the checks; `bind` gives the values of a query's
   parameters in position order, for `mergus-publish` to run.
6. `probe_version` reads `producer.compiler_version` and compares it with `MENURA_VERSION`.

## Dependencies

- `mergus-contracts`: the pin, the program name and the contract names (MG-REQ-0207).
- `mergus-ports`: the `Process`, `Environment`, `FileSystem` and `Network` ports, the download and
  the archives.
- `jsonschema`, `serde_json`: validation of the printed documents against the schemas
  embedded from `vendor/menura/1.7.0/`.
- `thiserror`: `MenuraError`.
