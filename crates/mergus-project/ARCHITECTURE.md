# mergus-project architecture

## Main types

| Type | Role |
|---|---|
| `Declaration`, `Column`, `Input`, `Code` | One `*.model.yaml` of Pauta, with the lines of its fields and the text of its code |
| `Rule`, `Fault` | A rule of Pauta, and what breaks one: its file, line, column and text |
| `Query` | The SQL of a model once read: the names of each input, its tree, and whether its data say its columns |
| `DataType` | A type of Pauta and its equivalences with DuckDB |
| `Layout` | The declarations and the models of a project |
| `Model`, `ModelLanguage` | One declaration that is computed: name, path, SQL or Python |
| `LoadedTable` | A table of a connection and its name in `raw` |
| `Renamed`, `Rename`, `RenameError` | What a rename reads, the lines that it changes, and why there is none |
| `ProjectError` | A problem with its `MG-####` code, message and path |
| `NameKind` | What an invalid name names: model, folder, schema, source or seed |
| `LayoutError` | A port failure, a broken bundled schema, or every `ProjectError` found |
| `Configuration` | `project.toml` and the sources |
| `ConfigFile` | One configuration file: path, JSON value, canonical JSON |
| `SecretForm`, `SecretUse` | How a secret reference is written; one reference of a file: key, form and line (MG-REQ-1008) |
| `Source` | One source: the stem of its file, and the file |
| `ConfigKind` | Project, source or folder, which picks the schema of `schemas/` of this crate |
| `ModelOptions` | The effective options of one model |
| `Effective` | One option: a single `Setting`, or the `Setting` of each list item |
| `Setting`, `Origin` | A JSON value and where it comes from: file and line, or default |
| `Identifier`, `IdKind` | A stable identifier and the kind that picks its prefix |
| `Renames` | The entries of `ids.toml`: current name to stored identifier |
| `Seeds`, `Seed` | The seeds, their problems and warnings; each seed's columns, delimiter, header and hash |
| `ProjectWarning` | A warning with its `MG-####` code and path, which never fails a read |
| `PythonModel`, `PythonStep` | A `.py` model: its steps in file order, its result, its `lib` fingerprint inputs |
| `StepInput`, `InputSource` | What each parameter reads: a step, a model or a raw table |
| `PythonModelError` | A problem of a `.py` model, `MG-0618` to `MG-0626`, inside `ProjectError::Python` |
| `PythonLib`, `PythonLibModule` | The modules of `lib/`: path, hash and the `lib` modules each imports |
| `ReadProject`, `ReadModel` | The whole project as stage 1 of a run gives it, and one model of it |
| `Identifiers` | Gives each object its identifier and collects the ones given twice |

Functions: `read_layout`, `read_declarations`, `read_query`, `prepare_queries`, `check_result`, `declared_result`, `read_configuration`, `read_model_options`, `comparable`, `is_valid_name`, `suggest_valid_name`, `closest_name`, `read_renames`, `derive_identifier`, `read_sql_steps`, `read_seeds`, `read_python_model` and `read_python_lib`.

## Data flow

1. `files.rs` walks `models/` and `sources/`, entries in the port's sorted order, and reads every
   `*.model.yaml` and the code that each names. `yaml.rs` keeps the line of every value.
2. `schema.rs` checks each against the JSON schema of `vendor/pauta/` (`T002`), and `script.rs` the
   restrictions of YAML that Pauta has (`T001`). With no fault it is a `Declaration`.
3. `names.rs` writes the tables and columns that one says of another as they are declared.
4. `fields.rs` and `values.rs` check each field against the whole project: `T0xx` and `T1xx`.
5. `read_query` parses the SQL with the `SqlParser` port and walks its tree: a relation that is no
   input or `WITH` in sight, a function out of the list and a statement that is no query are
   `T202` and `T203`, with the line and the column in the file. `pivot.rs` reads each `PIVOT`, whose
   tree says nothing of its source, from the text.
6. `prepare_queries` makes an empty table for each input in one locked session, and compares what
   DuckDB describes with the declared columns: `T202`, `T204` and `T205`.

## Configuration flow

1. `read_configuration` reads `project.toml`, then each `sources/*.toml` in the port's order.
2. Each file is parsed as TOML 1.0 with the line of every key and value, and mapped to JSON;
   string values with `${`, `{{` or `{%` are reported, as are NaN and infinite floats.
3. The JSON is validated against the bundled schema of its kind; unknown keys get the closest
   allowed key of their place.
4. The canonical JSON is the RFC 8785 form of `mergus-contracts`.

## Folder options flow

1. `read_model_options` takes the `Layout` and walks `models/` and its folders, sorted, reading
   each `mergus.toml` like the other configuration files.
2. Top-level keys other than `all` that name no model of the folder, by its file, are reported
   and removed;
   the rest is validated against `folder.schema.json`. Problems of a file are sorted by line,
   code and key.
3. With no problem, each model gets its levels, most specific first: its section, `[all]` of
   its folder, then `[all]` of each parent up to `models/`, unless `inherit = false`.
4. Each option takes the first level that sets it, else its default; `null` stands for an option with no value.

## Identifiers flow

1. `read_renames` reads `ids.toml` if present: only `[model]` and `[source]`, each value an
   identifier of its table's prefix, no identifier twice. Every value is reserved.
2. The caller creates `Identifiers` with the `Renames` and asks for each object in a fixed
   order: models and sources by name, source tables under their source's identifier, columns
   under their model's or table's identifier.
3. A model or source with an entry takes it; any other object takes the SHA-256 derivation of
   MG-REQ-0369 with the first `<n>` from 0 whose result is not reserved.
4. `finish` returns every identifier given to a second object, naming both and their files.

## Seeds flow

`read_seeds` reads the valid configuration's `[seeds.*]` and the `seeds/*.csv` stems: undeclared
files, declarations without files and unknown types are problems; each declared file is hashed and
warns above `LARGE_SEED_BYTES`. Unknown seed keys are found by the schema and reported as `MG-0615`.

## Python models flow

A file that does not parse stops at its syntax error, `MG-0626`, with its path.

1. `read_python_lib` lists `lib/*.py` in the port's order and parses each through the
   `Python` port; each module keeps its hash and the `lib` modules it imports: absolute
   imports whose first name part is a module stem.
2. `read_python_model` parses the model the same way. Its public top-level functions, async
   ones excepted, are its steps. Each step's returns give its engine (`returns.rs`); a
   `.format` call on a literal counts when it is on the line of a return.
3. Each parameter resolves to another step, a model other than this one, then a raw table
   (`wiring.rs`); unresolved ones get the closest candidate within 3 edits. A depth-first walk
   in file order finds the cycles between steps, each from its first step.
4. The result step must exist, and every call of the file is checked for eager methods and
   `DataFrame` on the names `polars` is bound to (`eager.rs`).
5. Problems come in that order; with none, the model gets its `lib` inputs, followed through
   the modules' own imports.

## Dependencies

- `mergus-ports`: the `FileSystem`, `SqlParser`, `Database` and `Python` ports and the Python tree, `is_column_type` and `PortError`.
- `mergus-contracts`: `canonical_json`, the RFC 8785 serializer, and `hash::sha256`, the
  SHA-256 of derived identifiers and seeds behind a Mergus interface (MG-REQ-0186).
- `toml` 0.9.8, with `toml_parser` 1.0.4 in `Cargo.lock`: the last releases that parse TOML
  1.0 rather than 1.1.
- `jsonschema` 0.63 without default features (no file or network resolution).
- `saphyr-parser`: the events of YAML 1.2, with the place of each.
- `icu_normalizer`: Unicode NFC, in which names are compared.
- `serde_json`: the JSON values.
- `thiserror`: derives the error types.
- Base32 is written in this crate and tested against the vectors of RFC 4648.
- `mergus-sim`, as a dev-dependency only: the in-memory file system and the recorded Python
  trees of the tests.
