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
| `MenuraError` | `Missing` and `Version` (`MG-0206`), `Command` (`MG-0207`) |
| `install_command` | The `cargo install` command of the pinned release (MG-REQ-0299.3) |

## Data flow

1. A caller builds `Menura` with its ports and calls `probe_version` with the model path.
2. `command.rs`, the one module that spells Menura's commands, runs
   `menura migrate --model <path>` with the `PATH` of the `Environment` port. A program that
   is not found is `MenuraError::Missing`.
3. `read_output` accepts standard output for status 0, and for status 1 only a validation
   report. The document must match the vendored schema and carry the command's contract. A
   compile error at status 1 gives its messages, any other status its standard error, both as
   `MenuraError::Command`.
4. `validate` reads the report into `Finding`s; `integrity_checks` keeps the document with the
   `model_hash` and `schema_document_id` the caller gave.
5. `IntegrityChecks::checks` reads the checks; `bind` gives the values of a query's
   parameters in position order, for `mergus-runtime` to run.
6. `probe_version` reads `producer.compiler_version` and compares it with `MENURA_VERSION`.

## Dependencies

- `mergus-contracts`: the pin, the program name and the contract names (MG-REQ-0207).
- `mergus-ports`: the `Process` and `Environment` ports.
- `jsonschema`, `serde_json`: validation of the printed documents against the schemas
  embedded from `vendor/menura/1.2.0/`.
- `thiserror`: `MenuraError`.
