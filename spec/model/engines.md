---
id: model-engines
title: Segments, boundaries between engines and the confined Polars child
crate: mergus-plan
phase: "0.4"
status: draft
depends_on: [model-python]
---

# Engines

Cost lives at the boundaries between engines. From phase 0.9 a model has one engine
(decision 0128), so a boundary exists only where a model of one engine reads a model of the
other, and where a Polars model reads or writes a store, which DuckDB alone does. From phase 0.10 every "Polars
model" and "Polars step" of this file is a model in Python, with any library (MG-REQ-0620).

| Polars level | When | How |
|---|---|---|
| native | Not available | Plan executed by Polars in Rust, in process |
| in-process | Not available | Python in the Mergus process |
| subprocess | Every Polars model | Separate confined process, Arrow batches over pipes (MG-REQ-0679) |

### MG-REQ-0631 · Fused segments

Consecutive steps of the same engine MUST be fused into one segment: one DuckDB query (a CTE
chain) or one chained LazyFrame:

1. MG-REQ-0631.1: steps are fused only inside one model.
2. MG-REQ-0631.2: a `.sql` model is one step, named like the model, and so one segment
   `{index: 0, engine: duckdb, steps: [<model name>]}`. Every model in a plan has at least one
   segment. From phase 0.9 the steps of every model, with their names, are the ones of
   MG-REQ-0671 and MG-REQ-0672, and every model is exactly one segment, since a model has
   one engine. From phase 0.10 the first sentence of .2 holds again, for a model of either language
   (MG-REQ-0671.6).

- Kind: behavior
- Verify: test `mg_req_0631_consecutive_steps_fused`
- Decision: 0189

### MG-REQ-0632 · Column pruning across boundaries

At each boundary Mergus MUST transfer only the columns the next segment uses.

- Kind: behavior
- Verify: test `mg_req_0632_boundary_transfers_used_columns_only`

### MG-REQ-0633 · Adaptive transport

- Status: retired
- Reason: replaced by MG-REQ-0679; every boundary crosses as an Arrow stream, so there is no transport to choose.
- Kind: behavior
- Verify: test `mg_req_0633_transport_falls_back_to_parquet`
- Decision: 0128

### MG-REQ-0634 · Type passport

Before execution, the schema at every boundary MUST be checked. A conversion that loses
information MUST block the run (MG-REQ-0180). Types are checked again at execution:

1. MG-REQ-0634.1: the caller gives the planner each step's output columns, with their DuckDB
   type names as `DESCRIBE` writes them. For a Polars step, these are the types of its empty
   frame (MG-REQ-0679), mapped to DuckDB names.
2. MG-REQ-0634.2: these types lose information across a DuckDB to Polars boundary, and only
   these: `HUGEINT`, `UHUGEINT`, `UNION`, `BIT`, `INTERVAL`, `DECIMAL` with more than 38 digits,
   and any type name the planner does not know. Every other conversion is lossless.
3. MG-REQ-0634.3: a lossy column is an error of the `Type passport` gate (MG-REQ-0720). It
   names the model, the step, the column and its type. Its code is the next free `MG-07xx`,
   with exit code 1.

- Kind: behavior
- Verify: test `mg_req_0634_lossy_boundary_blocks`

### MG-REQ-0635 · Polars level falls back

Mergus MUST pick the highest Polars level a step qualifies for and fall back to the next one
on any mismatch (for example Polars versions), never losing correctness. The native level is
an optimization, never a requirement:

1. MG-REQ-0635.1: the levels, from highest to lowest, are `native`, `in_process` and
   `subprocess`. A segment takes the lowest level that any of its steps qualifies for.
   Fusion never splits a segment because of a level.
2. MG-REQ-0635.2: `polars_reason` is `qualified` when the segment runs at the highest level,
   `version_mismatch` when a higher level was refused because the Polars versions differ, and
   `not_available` when the higher levels are not in this build.
3. MG-REQ-0635.3: until a phase adds them, `native` and `in_process` are not available. Every
   Polars segment is `subprocess` with reason `not_available`. When `subprocess` itself fails,
   for example because Polars is missing, the step fails at execution with a typed error.

- Kind: behavior
- Verify: test `mg_req_0635_polars_level_fallback`
- Until: 0.10 (replaced by MG-REQ-0627, decision 0189)

### MG-REQ-0636 · Isolation in server mode

In server mode, every Polars step with Python code MUST run isolated, with no access to
credentials, the network or files outside its work directory:

1. MG-REQ-0636.1: the isolation of every Polars step is the one of MG-REQ-0679.1.
   No secret value is in the child's environment, its arguments or the files
   of its working directory, and the step's working directory is fresh for each step and
   each run. The child is confined in every mode (MG-REQ-0688).

- Until: 0.10 (replaced by MG-REQ-0628, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0636_server_mode_isolates_python`
- Depends: MG-REQ-0006

### MG-REQ-0688 · The Python child is confined

From phase 0.9 the Python child of a Polars model (MG-REQ-0679) MUST be confined by the
operating system, in every mode, before it loads any user code:

1. MG-REQ-0688.1: it can open no network connection of any kind.
2. MG-REQ-0688.2: it can write only inside its working directory (MG-REQ-0679.4), and read
   only that directory, the Python environment it runs in (MG-REQ-0681, MG-REQ-0682, MG-REQ-0627) and what
   the operating system gives every program to start: its own libraries and data, and from phase 0.10 the files that
   MG-REQ-0628.1 gives, each one alone and for reading only. It cannot
   read the project, the rest of the work folder, the stores, the keychain or any other file of
   the user's home. On Windows it also writes in the folder the system creates for its
   AppContainer, which it shares with no other child and which ends with it (MG-REQ-0688.8).
3. MG-REQ-0688.3: it can start no other process.
4. MG-REQ-0688.4: its environment is the allowlist of MG-REQ-1003, and no secret value is
   in its arguments, its pipes or its working directory.
5. MG-REQ-0688.5: the confinement uses the mechanism of each platform of MG-REQ-1601 that
   needs no administrator right. On a machine where it cannot be applied, the model does
   not run: Mergus stops before starting the child with a typed error, with the next free
   `MG-06xx` code and exit code 1, that names the missing mechanism. `mergus doctor` reports
   the same finding before any run. Mergus never runs the Python of a model unconfined (that of a connection has the limits of MG-REQ-0468) and never says
   a child is confined when it is not.
6. MG-REQ-0688.6: a denied action reaches the user code as the operating system's error,
   and so as the step's error of MG-REQ-0679.5. A datagram that the system drops without an
   error on the sender, as Windows does, gives none: what counts is that it never arrives.
7. MG-REQ-0688.7: Mergus changes the permissions only of directories it creates itself, in its
   cache and in the run's work directory. When the operating system would need them changed on
   an interpreter the user configured (MG-REQ-0682, MG-REQ-0627), the model does not run: the error of
   MG-REQ-0688.5 names the directory and gives the command that lets the child read it.
8. MG-REQ-0688.8: what confining one child leaves in the operating system is removed when the
   child ends, and what a crash left is removed by the next run.
9. MG-REQ-0688.9: it can change nothing of a process outside its confinement, such as its limits,
   its priority or its processors, nor signal it, and on Linux it can watch no directory.
10. MG-REQ-0688.10: from phase 0.10 the test proves on Linux, macOS and Windows that it cannot read the
   memory, the arguments or the environment of any other process, Mergus's own first.

- Until: 0.10 (replaced by MG-REQ-0628, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0688_python_child_confined`
- Phase: 0.9
- Decision: 0128, 0153, 0155
- Depends: MG-REQ-0006, MG-REQ-1003

### MG-REQ-0637 · Non-determinism detector

For published models, Mergus MUST flag operations that can return different results on the
same data (DuckDB: `LIMIT` without `ORDER BY`, `ANY_VALUE`, `random()`, `now()`; Polars:
`unique()` without `keep`, `first()` without a prior sort) and block publication unless the
model declares them in `nondeterministic = [...]`:

1. MG-REQ-0637.1: the names declared in `nondeterministic` are `limit_without_order`,
   `any_value`, `random`, `now`, `unique_without_keep` and `first_without_sort`.
2. MG-REQ-0637.2: SQL is checked on the tree of the `SqlParser` port, never on the text:
   - a `LIMIT` in a `SELECT` with no `ORDER BY` at the same level;
   - a call of `any_value`, `random` or `now`, matched by function name without case.
3. MG-REQ-0637.3: Polars is checked on the tree of the `Python` port, in the model file and,
   from phase 0.9, in the `lib` modules it imports:
   - a `.unique(` call without a `keep` keyword;
   - a `.first(` call with no `.sort(` earlier in the same method chain.
4. MG-REQ-0637.4: an operation that a published model does not declare is an error of the
   `Determinism` gate (MG-REQ-0720). It names the model, the step, the name and the location.
   Its code is the next free `MG-07xx`, with exit code 1.
5. MG-REQ-0637.5: from phase 0.10 nothing of this rule stops a model, in SQL or in Python: `LIMIT`, `random()` and the rest are what
   the person wrote. What may give other rows with the same data is a notice, with its line and its fix, in `validate`, in `plan`, in the line of the
   editor (MG-REQ-1408.4), and so in `review` (MG-REQ-1317). A name in `nondeterministic` silences it.
6. MG-REQ-0637.6: from phase 0.10 the clock is no problem of the person and gives no notice: a model that reads it is computed again when
   the clock moves (MG-REQ-0711.4). Chance gives the notice of .5: `random()` and `SAMPLE` with no seed in a query, and in Python the functions of `random` and
   `numpy.random` with no seed given before, and a call `.sample(` with neither `seed` nor `random_state`. Its fix is to give a seed.
   .3 no longer applies, because a call named `unique` or `first` may be of any library. The order of the rows of a result is never
   a notice: a table has none (MG-REQ-0638).

- Kind: behavior
- Verify: test `mg_req_0637_nondeterminism_flagged`
- Decision: 0189, 0190

### MG-REQ-0638 · Row order never matters

Fingerprints, tokens and hashes MUST NOT depend on row order.

- Kind: behavior
- Verify: test `mg_req_0638_hashes_independent_of_row_order`

### MG-REQ-0639 · Column names DuckDB cannot tell apart are numbered

When the output of a step holds two columns whose names are equal, letter case aside (DuckDB
does not tell `Nombre` from `nombre`; Polars does), Mergus MUST keep the first as written and
give each later one the name `<name>_<n>`, with the smallest `n` from 1 that no column of the
output holds, letter case aside. Columns are taken in output order. No column is dropped or
joined, no other name changes, and the run goes on.

1. MG-REQ-0639.1: this covers the output columns of MG-REQ-0634.1 of every DuckDB step, of
   every Polars step that a DuckDB step reads, and of the result of every model. A Polars
   step read only by Polars steps keeps its names: Polars tells them apart.
2. MG-REQ-0639.2: the same name twice (`SELECT a, a`) is numbered the same way.
3. MG-REQ-0639.3: the numbered name is the one later steps, the output contract and gold
   see. It depends only on the step's output columns and their order, so it is the same in
   every run.
4. MG-REQ-0639.4: the plan and the run report say, for each column named this way,
   `<model>, step <step>: <name> is stored as <new name>, because <first name> exists`.

- Kind: behavior
- Phase: 0.6
- Verify: test `mg_req_0639_clashing_column_names_numbered`
