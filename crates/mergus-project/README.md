# mergus-project

Read and validate the project: files, `project.toml`, folder `mergus.toml`.

## What it does

- Reads every `*.model.yaml` of `code/models/` and `code/sources/`, a declaration of Pauta with the
  text of its code (`read_declarations`, MG-REQ-0600), and gives one `Model` for each that is not
  of an external table (`read_layout`). What breaks a rule of Pauta is a `Fault` with the rule, the
  file and the line: `MG-0658` for the shape, `MG-0659` for the project, `MG-0660` for the data and
  `MG-0661` for the code and for what this version does not run yet. A file of SQL or of Python that
  no declaration names is `MG-0662` with its first declaration.
- Takes the name of a table from its declaration, in any language, and compares names in Unicode
  NFC and in lower case (`comparable`, MG-REQ-0387, MG-REQ-0608). The schema `gold` is published and
  no other is (MG-REQ-0389).
- Reads the SQL of a model (`read_query`): one query that reads only the inputs of its declaration,
  each by its local name, and calls only the functions of `src/pauta/functions.txt`
  (MG-REQ-0388, MG-REQ-0601, MG-REQ-0602, MG-REQ-0606). `prepare_queries` prepares each against empty
  tables, so that a query that DuckDB refuses, or that does not give the declared columns, is known
  without reading data (MG-REQ-0604).
- Never reads configuration in the code: no comment, decorator or import has meaning
  (MG-REQ-0301).
- Renames a table in every file that says it, all of them or none (`Renamed::plan`, MG-REQ-0387.4).
- Rejects source, environment, trigger and seed names that are not lowercase identifiers,
  `MG-0302`, with the suggestion of MG-REQ-0360 (MG-REQ-0305).
- Finds the closest known name for later errors (MG-REQ-0359).
- Reads `project.toml` and each `code/sources/<source>.toml`, the source named after the file stem
  (MG-REQ-0306), as TOML 1.0 validated by the schemas of `schemas/` of this crate (MG-REQ-0316):
  `MG-0303` to `MG-0305`, with file, line and the closest allowed key.
- Reads a secret reference as the table `{ secret = "<name>" }` or `{ file = "<path>" }`;
  `ConfigFile` holds the text of the table. A table that is not exactly one of them is
  `MG-0309`, and any other value `MG-0305` (MG-REQ-1008). `secret_references` lists every one
  of a file with its form and line.
- Rejects expressions in values, `MG-0306` (MG-REQ-0364), and NaN or infinite floats,
  `MG-0307`; returns each file as JSON and canonical JSON (MG-REQ-0318, MG-REQ-0365).
- Reads every folder `mergus.toml` of `models/` with the folder schema, which says when and how a
  model runs and never what it is (MG-REQ-0391); a
  section other than `[all]` that names no model of its folder is `MG-0308`, with the closest
  model name (MG-REQ-0331).
- Returns the effective options of each model: its section, `[all]` of its folder, then of
  each parent folder, the default (MG-REQ-0332); `inherit = false` skips the parents (MG-REQ-0334); every value has its
  origin, file and line, or `default` (MG-REQ-0335, MG-REQ-0367). `is_when_or_how` tells which
  of them no fingerprint has.
- Gives each model, source, source table and column a stable identifier, a prefix, `_` and 16
  base32 characters (MG-REQ-0368): the one stored for its current name in `ids.toml`
  (MG-REQ-0370), or one derived from its name with SHA-256 (MG-REQ-0369) that no `ids.toml`
  value has. A model moved to another folder keeps it (MG-REQ-0209). An invalid `ids.toml` is
  `MG-0310`, an identifier twice in it `MG-0311`, two objects with one identifier `MG-0312`
  (MG-REQ-0371).
- Checks each `code/seeds/<name>.csv` against its `[seeds.<name>]`: `MG-0613` to `MG-0616`
  (MG-REQ-0645); hashes it for the fingerprints of its readers, and warns with `MG-0617` above
  10,000,000 bytes (MG-REQ-0646).
- Reads each `.py` model through the `Python` port, parsed and never imported (MG-REQ-0611).
  Its public top-level functions are its steps, in file order; a public `async def` is
  `MG-0618` (MG-REQ-0612). A step that returns a string literal is DuckDB, any other
  expression Polars; an f-string, any binary operation, a bare variable, `.format(...)` of a
  literal, `None`, no `return` or both kinds is `MG-0619` (MG-REQ-0613). Each parameter reads
  a step of the file, a model, then a raw table or seed: an unresolved one is `MG-0620` with
  the closest name within 3 edits, `*args` or `**kwargs` `MG-0621`, a positional-only one
  `MG-0625`, a cycle of steps `MG-0622` (MG-REQ-0614). The step that the declaration names is the
  result, else `MG-0623` (MG-REQ-0615). An eager call anywhere in the file is `MG-0624`
  (MG-REQ-0616). A model or `lib` file that is not valid Python is `MG-0626` (MG-REQ-0611.1).
  A public `async def` is reported once: its readers and a missing result do not repeat it.
- Reads each `code/lib/*.py` the same way and gives each `.py` model the `lib` modules it imports,
  directly or through each other, as fingerprint inputs `lib:<module>` = `sha256:<hex>`
  (MG-REQ-0618).
- Collects every problem, not only the first, each file's problems ordered by line, code and
  key.

## What it does not

- It performs no I/O itself: it calls the port only (MG-REQ-0004).
- It does not run Python models. A parameter's default value is allowed and never used.
- It does not load seeds, nor compute fingerprints: it gives their inputs to the caller.
