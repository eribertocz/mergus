---
id: project-project-toml
title: The project.toml file
crate: mergus-project
phase: "0.2"
status: draft
depends_on: [project-layout]
---

# project.toml

`project.toml` describes the project, never what a model does.

```toml
#:schema https://mergus.dev/schemas/project.schema.json
name = "sales"
mergus = ">=1.4, <2"

[warehouse]
catalog = { secret = "warehouse" }
data = "s3://my-company/sales"
encrypted = true
retention = "180 days"
```

| Table or key | Purpose | Defined in |
|---|---|---|
| `name` | Project name | here |
| `mergus` | Version requirement of the binary | here |
| `[warehouse]`, `[files]` | Kind of catalog, places, encryption and how long earlier versions are kept (phase 0.10; before it `[gold]`, `[raw]`, `[ops]`) | `storage/places.md` |
| `[environments.<name>]` | Environments | `environments/` |
| `[promotion]` | `branch`: the main branch promotion accepts | `environments/promotion.md` |
| `[schedule]`, `[[triggers]]` | Time zone, brake, fixed times and source checks | `run/scheduling.md` |
| `[alerts]` | Webhook and signing key of alerts | `observability/insight.md` |
| `[security]` | PII keys, identities, secret backends | `security/` |
| `[parameters]` | Typed values that models read as `$name` or as an argument (phase 0.9 only) | `model/parameters.md` |
| `[extensions]` | DuckDB extensions the project declares (phase 0.14) | `project/extensions.md` |
| `[python]` | `interpreter`: a Python to use instead of the managed environment, until phase 0.10 (MG-REQ-0627.2) | `model/python-environment.md` |
| `[recovery]` | `rpo`, `rto`, backups | `ops/recovery.md` |
| `[resources]` | Memory, threads, temporary disk | `ops/resources.md` |
| `strict_integrity` | Failed Menura integrity checks block publication | `quality/tests.md` |

### MG-REQ-0316 · TOML validated by schema

`project.toml`, every folder `mergus.toml` and every `sources/*.toml` MUST be TOML 1.0 and
valid against their published JSON Schemas. An unknown key, a wrong type or an invalid value
MUST be an error with file, line, and the closest valid key or value.

- Kind: behavior
- Verify: test `mg_req_0316_unknown_key_rejected_with_suggestion`

### MG-REQ-0317 · Literal values only

Configuration values MUST be literals. Variables, expressions and includes MUST NOT exist.
Until phase 0.10 values that change per run are passed as run parameters (`$run_date`).

- Kind: behavior
- Verify: test `mg_req_0317_configuration_has_no_expressions`
- Decision: 0201

### MG-REQ-0318 · Canonical form

Mergus MUST normalize every configuration file to canonical JSON (RFC 8785). Fingerprints
and versions are computed from the canonical form, so formatting changes never change a
fingerprint.

- Kind: behavior
- Verify: test `mg_req_0318_formatting_does_not_change_fingerprint`

### MG-REQ-0319 · Version pin

When `mergus` is set and the running binary is outside the range, Mergus MUST download and
run a version that satisfies it, as described in `distribution/`. With `--offline` and no
cached version, it MUST stop with exit code 1 before doing any work.

- Kind: behavior
- Verify: test `mg_req_0319_out_of_range_binary_switches_or_stops`
- Phase: 0.13
- Decision: 0018

### MG-REQ-0320 · Secrets only by reference

A literal secret in any configuration file (a URL with a password, a token, a private key)
MUST be a validation error. Secrets are written as `{ secret = "<name>" }` (MG-REQ-1008).

- Kind: behavior
- Verify: test `mg_req_0320_literal_secret_rejected`

### MG-REQ-0321 · Schema declared on the first line

`mergus init` and `mergus fmt` MUST write the `#:schema` line at the top of every TOML file
they create or format, so that editors validate and complete.

- Kind: behavior
- Verify: test `mg_req_0321_schema_line_written`

## Configuration schemas

| File | Schema | `$id` |
|---|---|---|
| `project.toml` | `crates/mergus-project/schemas/project.schema.json` | `https://mergus.dev/schemas/project.schema.json` |
| folder `mergus.toml` | `crates/mergus-project/schemas/folder.schema.json` | `https://mergus.dev/schemas/folder.schema.json` |
| `sources/*.toml` | `crates/mergus-project/schemas/source.schema.json` | `https://mergus.dev/schemas/source.schema.json` |

### MG-REQ-0361 · Configuration schema files

Each configuration schema MUST be a JSON Schema 2020-12 file at the path of the table above,
with that `$id`, closed objects (`additionalProperties: false`) and a `description` on every
node. It MAY use, besides the keywords of contract schemas, `type` as an array of types,
`oneOf`, `pattern`, `patternProperties`, `minimum`, `maximum`, `default` and `examples`, and nothing
else. Tables keyed by a name, such as one table per model, use `patternProperties` with the
name pattern of MG-REQ-0305, and from phase 0.10 the names of MG-REQ-0608 for a table. It has no `contract`
or `contract_version` property: configuration files are not contract documents, so they live
with the crate that reads them, not in `schemas/`.

- Kind: behavior
- Verify: test `mg_req_0361_configuration_schemas_are_closed`
- Decision: 0018, 0019, 0020, 0201

### MG-REQ-0362 · Keys known in phase 0.2

A key MUST be in a configuration schema only once the rule that gives it meaning is due. In
phase 0.2 the schemas hold exactly:

1. MG-REQ-0362.1: `project.toml`: `name` (required, a name of MG-REQ-0305), `mergus` (a
   version requirement such as `">=1.4, <2"`), and the tables `[gold]`, `[raw]` and `[ops]`,
   each with `profile` and `location`, both strings, and from phase 0.3 the optional
   `catalog` (a path, or a secret reference of MG-REQ-1001 for `cloud`) and `data_path`
   (a string) of MG-REQ-0521; from phase 0.10 the three tables are `[warehouse]`, `[files]`,
   `[mergus]` and `[operations]` (MG-REQ-0538.5, MG-REQ-0536);
2. MG-REQ-0362.2: folder `mergus.toml`: the table `[all]` and one table per model, each with
   the options of MG-REQ-0366, from phase 0.10 of MG-REQ-0391;
3. MG-REQ-0362.3: `sources/*.toml`: no key in phase 0.2, when the source schema is the one
   open object of MG-REQ-0361 and any key is accepted. From phase 0.3 it holds the keys of
   MG-REQ-0376.

Each later phase adds its keys as a minor version of the schema (MG-REQ-0204).

- Kind: behavior
- Verify: test `mg_req_0362_only_due_keys_are_known`
- Depends: MG-REQ-0391
- Decision: 0018, 0019, 0020, 0042, 0201

### MG-REQ-0363 · What a literal secret is

For MG-REQ-0320, a string value is a literal secret when it does not start with `secret:` and:

1. MG-REQ-0363.1: it is a URL with a password in its user information (`<scheme>://<user>:<password>@`);
2. MG-REQ-0363.2: it contains `-----BEGIN ` followed, on the same line, by `PRIVATE KEY-----`;
3. MG-REQ-0363.3: or its key ends with `password`, `passwd`, `secret`, `token`, `api_key`,
   `apikey` or `private_key`, compared without case, and the value is not empty.

Strings inside arrays and inline tables are checked too; the key of an array item is the
key of its array. The `secret:` prefix is compared with case. Values that are not strings are
never literal secrets. The error names the file, the line and the key, never the value, ends
with exit code 6, and its hint shows the `secret:<name>` form.

- Kind: behavior
- Verify: test `mg_req_0363_literal_secrets_detected`
- Depends: MG-REQ-0320
- Decision: 0018

### MG-REQ-0364 · Expressions are rejected

For MG-REQ-0317, a string value that contains `${`, `{{` or `{%` MUST be an error naming the
file, line and key, with exit code 1. A key named `include` is an unknown key (MG-REQ-0316).

- Kind: behavior
- Verify: test `mg_req_0364_expressions_rejected`
- Depends: MG-REQ-0317
- Decision: 0018

### MG-REQ-0365 · TOML to canonical JSON

For MG-REQ-0318, a TOML document MUST map to JSON as: table to object, array to array,
string to string, boolean to boolean, integer to an integer number, float to a number (NaN and
infinities are an error with exit code 1), and each date or time to a string in the RFC 3339
form of TOML 1.0: `T` as separator, seconds always written, fractional seconds without
trailing zeros, `Z` for a zero offset. Comments and formatting are dropped. The result is then
serialized as RFC 8785.

- Kind: behavior
- Verify: test `mg_req_0365_toml_maps_to_canonical_json`
- Depends: MG-REQ-0318
- Decision: 0018

### MG-REQ-0376 · Keys of a source file

The schema of `sources/*.toml` MUST hold exactly these keys, and every other key is an error
(MG-REQ-0361). Durations are those of MG-REQ-0366.5; table names are names of MG-REQ-0305, from phase 0.10 of MG-REQ-0608.

1. MG-REQ-0376.1: `kind` (required): `database`, `files` or `rest`, and from phase 0.10 `python`, with the keys of MG-REQ-0467.7;
2. MG-REQ-0376.2: `mode`: `copy`, `connect` or `live`; `engine`: a name, which MG-REQ-0409
   checks; `raw`: a boolean; `retention`: a duration; from phase 0.10 only `engine` is left (MG-REQ-0466.2, MG-REQ-0545.1);
3. MG-REQ-0376.3: `connection` (required when `kind` is `database`, unless `engine` is
   `duckdb` and `location` is set) and `replica`: secret references of MG-REQ-1001;
4. MG-REQ-0376.4: `location` (required when `kind` is `files`): a non-empty string, a local
   directory relative to the project root or an object-store URL prefix; with
   `kind = "database"` and `engine = "duckdb"`, the path of a `.duckdb` file relative to the
   project root (MG-REQ-0421);
5. MG-REQ-0376.5: the source options of `extract/source-care.md`: `load` (`low`, `normal` or
   `high`), `max_connections` (an integer from 1), `window` (`"HH:MM-HH:MM"`, 24-hour, which
   may cross midnight) and `query_timeout` (a duration); and `overlap` (a duration);
6. MG-REQ-0376.6: `tables`: one table per declared table, each with the options of
   `extract/loads.md`: `key` (a name or a non-empty list of names), `incremental` (a name),
   `overlap`, `deletes` (`column:<name>`, `compare` or `none`), `delete_check` (`every_run`,
   `hourly`, `daily` or `weekly`) and `delete_window` (a duration); with `kind = "files"`,
   also `path` (required: a glob under `location`) and `format` (required: `parquet`, `csv` or
   `json`), and from phase 0.6 the keys of MG-REQ-0451;
   from phase 0.6, the source table `pii` of `security/pii.md`, whose keys MG-REQ-1031.1 checks
   and whose values are `"block"`, `"pseudonymize"`, `{ pseudonymize = "text" | "email" |
   "digits" }`, `{ allow = true, reason = <non-empty string> }` or `{ none = true, reason =
   <non-empty string> }`;
7. MG-REQ-0376.7: with `kind = "rest"`, until the rules of `extract/rest.md` are due, the
   source is the one open object of MG-REQ-0361: any other key is accepted.
8. MG-REQ-0376.8: from phase 0.10 each table takes `name`, its name in `raw` when it is not that of the source (MG-REQ-0387.2), and `optional`, a boolean (MG-REQ-0755.2).

- Kind: behavior
- Verify: test `mg_req_0376_source_keys`
- Phase: 0.3
- Depends: MG-REQ-0361, MG-REQ-0401, MG-REQ-1001
- Decision: 0031, 0201

### MG-REQ-0383 · No syntax of Mergus's own

A value of a project file that expresses an operation on data MUST be written in the syntax of
the engine that performs it: a DuckDB SQL expression, a DuckDB type name or a DuckLake
partition function, exactly as their documentation writes it. Every other value MUST use
TOML's own types: strings, numbers, booleans, arrays and tables. Mergus MUST NOT add a
notation of its own, and MUST accept only a subset of the engine's syntax, never an extension
of it.

From phase 0.10 a declaration has the YAML and the fields of Pauta, and nothing that Pauta does not define.

- Kind: process
- Verify: review `no-invented-syntax`
- Phase: 0.9
- Decision: 0109, 0201

### MG-REQ-0384 · Durations, times and delete columns in standard syntax

From phase 0.9, every project file MUST accept these forms, with no notation of Mergus's own
(MG-REQ-0383):

1. MG-REQ-0384.1: a duration (`fresh`, `retention`, `query_timeout`, `overlap`,
   `delete_window`, `[limits] wall_time`, `every` of a trigger, the model option
   `wall_time`, and `max` of freshness) is a DuckDB interval text, such as `"6 hours"`, `"90 days"` or `"1 day 12 hours"`: one or more parts, each a positive
   integer, a space and a unit, `second`, `minute`, `hour` or `day`, singular or plural. Its
   value is what DuckDB's cast to `INTERVAL` gives. Options that accepted only some units
   accept the same smallest unit as before.
2. MG-REQ-0384.2: a source `window` is the inline table `{ start = HH:MM:SS, end = HH:MM:SS }`,
   both TOML local times, with the meaning of MG-REQ-0430.
3. MG-REQ-0384.3: `deletes` names a logical-delete column as the inline table
   `{ column = "<name>" }`, with the meaning of MG-REQ-0415.2.
4. MG-REQ-0384.4: any other value is a validation error with exit code 1 that shows the
   accepted form. The forms `<n>m|h|d|s` (MG-REQ-0366.5, MG-REQ-0718.1),
   `"HH:MM-HH:MM"` and `column:<name>` are deprecated: they keep working with a warning, with
   the next free `MG-03xx` code, that shows the new form, and `mergus migrate --project`
   rewrites them. Phase 0.10 removes them (MG-REQ-1546.1). Command-line flags such as `--timeout` keep their own form.

- Kind: behavior
- Verify: test `mg_req_0384_standard_values`
- Phase: 0.9
- Depends: MG-REQ-0383, MG-REQ-0415, MG-REQ-0430, MG-REQ-1546
- Decision: 0110

### MG-REQ-0385 · Every key documents itself

Every property of the JSON Schemas of `project.toml`, of a folder `mergus.toml` and of
`sources/*.toml` MUST carry a `description` of one sentence or more, its `default` when it has
one, and `examples` with at least one valid value. The reference of every TOML key
(MG-REQ-1782) is generated from them; from phase 0.14 its Spanish text comes from the message files
(MG-REQ-1716.2).

1. MG-REQ-0385.1: a table carries, as its first example, a whole valid table.

- Kind: process
- Verify: check `schema-documented`
- Phase: 0.9
- Decision: 0131
