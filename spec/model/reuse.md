---
id: model-reuse
title: Macros and seeds
crate: mergus-project
phase: "0.4"
status: draft
depends_on: [model-sql]
---

# Reuse: macros and seeds

Shared SQL is a DuckDB macro in `macros/`, in as many files as the user likes. Mergus ships
preset macros for what DuckDB lacks; one is copied into `macros/mergus.sql` the first time it
is used, and from then on it is the project's (MG-REQ-0690). Shared Polars code is a Python
function in `lib/` (MG-REQ-0618).

```sql
-- macros/finance.sql
CREATE MACRO safe_div(a, b) AS CASE WHEN b = 0 THEN NULL ELSE a / b END;
CREATE MACRO clean_sales(t) AS TABLE SELECT * FROM query_table(t) WHERE status <> 'VOID';
```

### MG-REQ-0641 · Macros are DuckDB macros only

Files in `macros/` MUST contain only `CREATE MACRO` statements (scalar or table). Text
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

- Kind: behavior
- Verify: test `mg_req_0642_macro_name_clash_rejected`

### MG-REQ-0643 · Macros loaded per session

Every DuckDB session that runs a segment MUST load the project's macros before executing.

- Kind: behavior
- Verify: test `mg_req_0643_macros_loaded_in_each_session`

### MG-REQ-0644 · Fingerprint by use

Changing a macro MUST change the fingerprint only of models that call it, directly or
through another macro:

1. MG-REQ-0644.1: calls are the function names of the `SqlParser` tree, matched without case
   against the project's macros:
   - for a model, the tree of its query;
   - for a scalar macro, the tree of `SELECT <macro_definition>`;
   - for a table macro, the tree of its `macro_definition`.
2. MG-REQ-0644.2: a model uses every macro reachable from its calls. Each used macro enters
   the fingerprint's `inputs` as `macro:<name>` (the lowercase name), valued
   `sha256:<hex of the SHA-256 of its macro_definition>`.

- Kind: behavior
- Verify: test `mg_req_0644_macro_change_refingerprints_callers_only`

### MG-REQ-0690 · Preset macros are copied into the project

Mergus MUST carry a set of preset macros, each a `CREATE OR REPLACE MACRO` statement in
DuckDB SQL. A preset macro MUST exist in a project only as text in `macros/mergus.sql`,
written there the first time it is used:

1. MG-REQ-0690.1: the runtime offers the operations `add` and `restore` of a preset macro.
   `add` appends the macro's statement to `macros/mergus.sql`, creating the file with a
   first comment line that says what it holds, and does nothing when the file already
   defines that name. `restore` replaces the statement of that name with the preset text and
   leaves every other statement as written. `mergus macro add <name>`,
   `mergus macro restore <name>` and `mergus macro ls` are their commands; `ls` lists each
   preset macro with its state: `absent`, `preset` or `edited`.
2. MG-REQ-0690.2: `macros/mergus.sql` is a macro file like any other (MG-REQ-0641 to
   MG-REQ-0644): the user may edit it, and a macro of it is fingerprinted by its definition.
   Mergus writes no other file of `macros/` and never removes a macro.
3. MG-REQ-0690.3: no macro is loaded unless a file of `macros/` defines it. A model that
   calls a preset macro the project does not define gets the unresolved-function error with
   the fix `mergus macro add <name>`.
4. MG-REQ-0690.4: a preset name defined in another file of `macros/` is the clash of
   MG-REQ-0642.3, naming both files.
5. MG-REQ-0690.5: a new Mergus version never changes `macros/mergus.sql`. `ls` shows
   `edited` for a macro whose definition differs from the preset of the running version.
6. MG-REQ-0690.6: the first preset macro is `title_case(s)`: it lowers the text, removes the
   spaces around it, and raises the first letter of each run of characters that are not a
   space, a hyphen or an apostrophe. `NULL` gives `NULL`, and the spaces between words are
   kept. Its text is:

```sql
CREATE OR REPLACE MACRO title_case(s) AS (
    array_to_string(
        list_transform(
            regexp_extract_all(lower(trim(s)), '[^\s\-'']+|[\s\-'']+'),
            lambda w: upper(w[1]) || w[2:]
        ),
        ''
    )
);
```

- Kind: behavior
- Verify: test `mg_req_0690_preset_macros_copied_into_project`
- Phase: 0.10
- Decision: 0128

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

- Kind: behavior
- Verify: test `mg_req_0645_seed_declared_typed_and_hashed`

### MG-REQ-0646 · Seeds stay small

A seed larger than 10 MB MUST produce a validation warning recommending a source:

1. MG-REQ-0646.1: 10 MB means 10,000,000 bytes. A seed of more bytes warns.
2. MG-REQ-0646.2: a warning is returned with the read project, beside any errors. It has a
   code, a message and the file, and it never fails the read. Its code is the next free
   `MG-06xx`, whose catalog file gives exit code 0.

- Kind: behavior
- Verify: test `mg_req_0646_large_seed_warns`
