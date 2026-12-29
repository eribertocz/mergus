---
id: model-sql
title: SQL models
crate: mergus-project
phase: "0.4"
status: draft
depends_on: [project-layout]
---

# SQL models

A `.sql` file is one DuckDB query with nothing added. From phase 0.10 it is the code of a declaration (`model/pauta.md`), whole, and reads the
tables of `inputs` by their local names (MG-REQ-0388):

```sql
SELECT s.*, c.segment
FROM sales s
JOIN customers c USING (customer_id)
```

### MG-REQ-0601 · One query per file

A `.sql` model MUST contain exactly one query statement (`SELECT`, `WITH … SELECT`,
`FROM …`). Any other statement MUST be a validation error. From phase 0.10 it is any one query of MG-REQ-0630.5.

- Kind: behavior
- Verify: test `mg_req_0601_sql_model_is_one_query`

### MG-REQ-0602 · Inputs deduced from the query

The inputs of a SQL model MUST be deduced by DuckDB's parser from the relations it names.
A CTE named like a model shadows the model inside that query. From phase 0.9 this holds for a
CTE written inside a step; a step cannot be named like a model (MG-REQ-0672), until
phase 0.10 (MG-REQ-0630.2). From then on the inputs are the declared ones, and the parser checks that the query reads
no other (MG-REQ-0388.2).

- Kind: behavior
- Verify: test `mg_req_0602_inputs_deduced_and_cte_shadows`
- Decision: 0201

### MG-REQ-0603 · Run parameters are bound

Values that change per run MUST be written as named parameters (`$run_date`) and bound at
execution, never substituted as text.

- Until: 0.10 (replaced by MG-REQ-0669, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0603_parameters_bound_not_substituted`
- Depends: MG-REQ-0007

### MG-REQ-0604 · Types checked without data

Mergus MUST obtain the output schema of every SQL step by preparing it in DuckDB without
executing it, and carry every type of this rule through a run, a preview and gold:

1. MG-REQ-0604.1: as they are: `BOOLEAN`, every integer up to 64 bits, `FLOAT`, `DOUBLE`,
   `DECIMAL`, `VARCHAR`, `BLOB`, `DATE`, `TIME` and every `TIMESTAMP`, with or without time zone and
   of any precision.
2. MG-REQ-0604.2: with another type that holds the same value: `HUGEINT` and `UHUGEINT`, which `sum`
   of an integer gives, as `DECIMAL(38,0)`; `ENUM`, `UUID` and `JSON` as `VARCHAR`; and an untyped
   `NULL` as `INTEGER`, as DuckDB does in a table it creates. A value that does not fit fails the
   step with `MG-0101`; it is never rounded.
3. MG-REQ-0604.3: every other type (lists, structs, maps, `INTERVAL`, `UNION`, `BIT`, `TIME` with
   time zone) is an error, with the next free `MG-06xx` code and exit code 1, that names the model,
   the column and its type, and writes the change that solves it, such as `to_json(tags)`,
   `unnest(tags)` or a cast. `validate`, `plan` and `dev` give it, not only `run`. Between two steps
   of the same model any type is allowed.
4. MG-REQ-0604.4: from phase 0.10 the types are those of Pauta, lists, `struct`, `map` and `json` included, with the equivalences of its document. The query gives the declared type, or one that
   fits in it without loss, and any other is `T205`: .2 and .3 no longer convert or refuse. Mergus proposes the cast that solves it.

- Kind: behavior
- Verify: test `mg_req_0604_sql_schema_by_prepare`
- Decision: 0163, 0201

### MG-REQ-0605 · Time zones work, in UTC

Every DuckDB session that runs a user's query MUST hold DuckDB's `icu` extension, compiled into the
binary, and have `TimeZone` `UTC`, or `parts.timezone` while the parts of a model are computed (MG-REQ-0650). So `AT TIME ZONE`, `date_trunc`, `extract` and the arithmetic
of a `TIMESTAMP WITH TIME ZONE` give the same result on every machine, with no download. A query that
DuckDB cannot prepare is an error of the model, with its file, never of the project's files.

- Kind: behavior
- Verify: test `mg_req_0605_time_zones_work_in_utc`
- Phase: 0.9
- Decision: 0163, 0201

### MG-REQ-0630 · A SQL model is the text of the person

From phase 0.10 a `.sql` model MUST be plain DuckDB SQL, and what runs MUST be the query as the person wrote it:

1. MG-REQ-0630.1: Mergus connects its local names to their tables (MG-REQ-0388) and stores its result.
   What it needs for that goes around the query and never inside it, changes no row, no column and no name, and is
   never written in the file. A line and a column in an error are those of the text in the editor.
2. MG-REQ-0630.2: a common table expression has any name that DuckDB takes. One named as an input hides it inside
   that query, as in SQL. `WITH RECURSIVE` is accepted at the top. No name is reserved for Mergus, and none is asked for or
   given: a file that has `_step1` keeps it, as a name like any other.
3. MG-REQ-0630.3: looking at a part (MG-REQ-0625) computes that expression with those it reads. A recursive one is computed
   whole.
4. MG-REQ-0630.4: the text changes only when the person asks, with `mergus fmt`, its button, or a rename
   that shows the lines first (MG-REQ-0387.4). Saving, running and publishing keep it byte by byte.
5. MG-REQ-0630.5: any query of DuckDB is accepted: `WITH`, windows, `PIVOT` with its values and without them, `UNPIVOT`, `UNNEST`, `VALUES`, `SUMMARIZE`, `DESCRIBE`, `QUALIFY`,
   `ASOF`, `LIMIT`, `SAMPLE`, `random()` and the rest, that reads its inputs and nothing else (MG-REQ-0606). What
   it gives are the declared columns (`T204`): for one that only its data can say, such as a `PIVOT` without values, that is checked when it runs.

- Kind: behavior
- Verify: test `mg_req_0630_sql_model_runs_as_written`
- Phase: 0.10
- Depends: MG-REQ-0387, MG-REQ-0388, MG-REQ-0671
- Decision: 0189, 0200, 0201

### MG-REQ-0606 · The SQL of a model has two locks

A query that a person writes, in a model or in a `query` check, MUST read its declared inputs and nothing else, and MUST change nothing. Two
locks hold it, each enough by itself for what it covers, and both are tried with the same attacks:

1. MG-REQ-0606.1: before it runs, Mergus reads the tree that DuckDB makes of the text (`SqlParser`, MG-REQ-0193), never the text, and holds it to a list of
   what is allowed: one statement that is a query; tables by the local names of its inputs (MG-REQ-0388); and the functions of a list that the release carries, made of
   DuckDB's own functions that read nothing outside. What is not on the list is refused, so a new function of DuckDB is refused until it is looked at. A function made by a person, in the project or in
   the store, is refused too.
2. MG-REQ-0606.2: DuckDB gives no such tree for a `PIVOT` without values. Mergus reads its parts, holds them to the same list, and refuses it when it
   cannot read one.
3. MG-REQ-0606.3: `FROM "orders.csv"` and a table look the same in the tree, so what decides is that the name is one of its inputs, never its form.
4. MG-REQ-0606.4: while it runs, the session of DuckDB has the store attached read only, access to anything outside them off (`enable_external_access = false`, with the data folder alone in
   `allowed_directories`) and its settings locked (`lock_configuration = true`). So a file, an address, an extension or a secret that got past the first lock still does not open. The folder of `allowed_directories` opens for
   writing too, so what stops a `COPY` into it is the first lock.
5. MG-REQ-0606.5: what is refused: `CREATE`, `INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, `COPY`, `ATTACH`, `INSTALL`, `LOAD`, `SET`, `PRAGMA`, `CALL`, permissions, `read_csv` and all
   that opens a file or an address, `duckdb_secrets`, `getenv` and the like. The error, with exit code 1, carries the rule of Pauta (`T202` or `T203`) and names the file, the line, the construct and what to do: only Mergus creates and changes tables, and data from outside come in by a connection.

- Kind: behavior
- Verify: test `mg_req_0606_model_sql_reads_only_the_stores`
- Phase: 0.10
- Depends: MG-REQ-0193, MG-REQ-0388, MG-REQ-0630
- Decision: 0200, 0201
