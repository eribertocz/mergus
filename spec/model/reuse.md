---
id: model-reuse
title: Functions shared by models
crate: mergus-project
phase: "0.4"
status: draft
depends_on: [model-sql]
---

# Reuse

From phase 0.10 what several models share is a model that they read, or a Python file that they name in `includes` (MG-REQ-0610.2). SQL has only the functions of
DuckDB, because Pauta takes no function of a project. What follows, macros in `macros/` and Python in `lib/`, is of 0.9.

```sql
-- macros/finance.sql
CREATE MACRO safe_div(a, b) AS CASE WHEN b = 0 THEN NULL ELSE a / b END;
CREATE MACRO months(first, n) AS TABLE
  SELECT first + to_months(m::INTEGER) AS month FROM range(n) AS r(m);
```

### MG-REQ-0641 · Macros are DuckDB macros only

Files in `functions/sql/` MUST contain only `CREATE MACRO` statements (scalar or table). Text
templating MUST NOT exist:

1. MG-REQ-0641.1: each macro file is run, through the `Database` port, in a fresh in-memory
   session opened with external access off and the configuration locked. No file, network,
   `ATTACH`, `INSTALL`, `LOAD` or `SET` can then succeed.
2. MG-REQ-0641.2: after the file runs, the session's catalog must hold only new macros:
   `duckdb_tables()`, `duckdb_views()`, `duckdb_sequences()`, `duckdb_types()`,
   `duckdb_indexes()` and `duckdb_schemas()` give the same rows as before the file ran. Any
   statement that DuckDB refuses, and any other object the file creates, is a validation
   error naming the file. Its code is the next free `MG-06xx`.
3. MG-REQ-0641.3: the macros are read from `duckdb_functions()`. They are the rows with
   `internal = false` and `function_type` either `macro` or `table_macro`, each with its
   `macro_definition`.

- Until: 0.10 (replaced by MG-REQ-0600, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0641_macros_only_create_macro`

### MG-REQ-0642 · Macro names are unique and safe

Macro names MUST be unique in the project and MUST NOT shadow a DuckDB built-in function:

1. MG-REQ-0642.1: names are compared without case.
2. MG-REQ-0642.2: a built-in is a row of `duckdb_functions()` with `internal = true` in the
   same fresh session before any macro file runs. Extensions that are not loaded are not
   built-ins.
3. MG-REQ-0642.3: each clash is a validation error naming both files, or the file and the
   built-in. Its code is the next free `MG-06xx`.
4. MG-REQ-0642.4: the names of Mergus's own macros, `as_of` (MG-REQ-0666), are reserved like
   built-ins. A project macro with a reserved name is the same validation error.

- Until: 0.10 (replaced by MG-REQ-0600, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0642_macro_name_clash_rejected`

### MG-REQ-0643 · Macros loaded per session

Every DuckDB session that runs a segment MUST load the project's macros before executing.

- Until: 0.10 (replaced by MG-REQ-0600, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0643_macros_loaded_in_each_session`

### MG-REQ-0644 · Fingerprint by use

Changing a macro MUST change the fingerprint only of models that call it, directly or
through another macro:

1. MG-REQ-0644.1: calls are the function names of the `SqlParser` tree, matched without case
   against the project's macros:
   - for a model, the tree of its query;
   - for a scalar macro, the tree of `SELECT <macro_definition>`;
   - for a table macro, the tree of its `macro_definition`;
   - for both, also the names followed by `(` in its statement, since the tree has no default
     value.
2. MG-REQ-0644.2: a model uses every macro reachable from its calls. Each used macro enters
   the fingerprint's `inputs` as `macro:<name>` (the lowercase name), valued
   `sha256:<hex of the SHA-256 of its statement>`: its `CREATE MACRO` statement as its file
   writes it, without comments and with each blank outside a literal or a quoted name
   as one space. So a default value, a parameter's name, order or type count like the body.
   The text of the whole file counts when it does not show exactly one statement of that macro,
   or holds a statement that is not a `CREATE MACRO`, which could change a default value.

- Until: 0.10 (replaced by MG-REQ-0600, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0644_macro_change_refingerprints_callers_only`
- Decision: 0161

### MG-REQ-0645 · Seeds

Each `seeds/<name>.csv` MUST be declared in `project.toml` as `[seeds.<name>]` with its column
types, and loaded as `raw.seed__<name>`. Its content hash is part of the fingerprint of the
models that read it:

1. MG-REQ-0645.1: `[seeds.<name>]` has the keys `columns`, required, a table of column name to
   DuckDB type name; `delimiter`, a one-character string defaulting to `,`; and `header`, a
   boolean defaulting to `true`. No other key is allowed. Type names are DuckDB column type
   names, as `DESCRIBE` writes them.
2. MG-REQ-0645.2: a CSV with no declaration, a declaration with no CSV, an unknown key and an
   unknown type name are each a validation error. Their codes are the next free `MG-06xx`.
3. MG-REQ-0645.3: a seed's hash is the SHA-256 of its file's bytes. It enters the fingerprint's
   `inputs` of each model that reads `raw.seed__<name>`, valued `sha256:<hex>`.
4. MG-REQ-0645.4: a run loads a seed into `raw.seed__<name>` when its hash differs from the
   one of its last successful load, and skips it otherwise. With `header = true` the first
   line is skipped, and values match the declared columns by position; an empty unquoted value
   is NULL. A file that is not UTF-8, has an unclosed quote or a record with another number of
   values, or a value that cannot be cast to its declared type, fails the load with the next
   free `MG-06xx` code and exit code 1, naming the seed, the line and the reason. The failure
   is recorded in `ops.loads` as a failed load (MG-REQ-0514).

- Until: 0.10 (replaced by nothing: a small table comes in by a connection, or is written with `VALUES`, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0645_seed_declared_typed_and_hashed`

### MG-REQ-0646 · Seeds stay small

A seed larger than 10 MB MUST produce a validation warning recommending a source:

1. MG-REQ-0646.1: 10 MB means 10,000,000 bytes. A seed of more bytes warns.
2. MG-REQ-0646.2: a warning is returned with the read project, beside any errors. It has a
   code, a message and the file, and it never fails the read. Its code is the next free
   `MG-06xx`, whose catalog file gives exit code 0.

- Until: 0.10 (replaced by nothing: a small table comes in by a connection, or is written with `VALUES`, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0646_large_seed_warns`
