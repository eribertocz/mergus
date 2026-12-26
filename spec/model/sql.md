---
id: model-sql
title: SQL models
crate: mergus-project
phase: "0.4"
status: draft
depends_on: [project-layout]
---

# SQL models

A `.sql` model is one DuckDB `SELECT` that can be pasted into DuckDB as is. In 0.9 and 0.10 its
top-level common table expressions are the steps of the model (`model/steps.md`); from phase 0.11 it is plain SQL, whole
(MG-REQ-0630).

```sql
-- models/gold/sales/fact_sales.sql
SELECT s.*, c.segment
FROM clean_sales s
JOIN clean_customers c USING (customer_id)
```

### MG-REQ-0601 · One query per file

A `.sql` model MUST contain exactly one query statement (`SELECT`, `WITH … SELECT`,
`FROM …`). Any other statement MUST be a validation error.

- Kind: behavior
- Verify: test `mg_req_0601_sql_model_is_one_query`

### MG-REQ-0602 · Inputs deduced from the query

The inputs of a SQL model MUST be deduced by DuckDB's parser from the relations it names.
A CTE named like a model shadows the model inside that query. From phase 0.9 this holds for a
CTE written inside a step; a step cannot be named like a model (MG-REQ-0672), until
phase 0.11 (MG-REQ-0630.2).

- Kind: behavior
- Verify: test `mg_req_0602_inputs_deduced_and_cte_shadows`

### MG-REQ-0603 · Run parameters are bound

Values that change per run MUST be written as named parameters (`$run_date`) and bound at
execution, never substituted as text.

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

- Kind: behavior
- Verify: test `mg_req_0604_sql_schema_by_prepare`
- Decision: 0163

### MG-REQ-0605 · Time zones work, in UTC

Every DuckDB session that runs a user's query MUST hold DuckDB's `icu` extension, compiled into the
binary, and have `TimeZone` `UTC`. So `AT TIME ZONE`, `date_trunc`, `extract` and the arithmetic
of a `TIMESTAMP WITH TIME ZONE` give the same result on every machine, with no download. A query that
DuckDB cannot prepare is an error of the model, with its file, never of the project's files.

- Kind: behavior
- Verify: test `mg_req_0605_time_zones_work_in_utc`
- Phase: 0.9
- Decision: 0163

### MG-REQ-0630 · A SQL model is the text of the person

From phase 0.11 a `.sql` model MUST be plain DuckDB SQL, and what runs MUST be the query as the person wrote it:

1. MG-REQ-0630.1: Mergus prepares the tables it names (MG-REQ-0388), binds its parameters (MG-REQ-0603) and stores its result.
   What it needs for that goes around the query and never inside it, changes no row, no column and no name, and is
   never written in the file. A line and a column in an error are those of the text in the editor.
2. MG-REQ-0630.2: a common table expression has any name that DuckDB takes. One named as a table hides it inside
   that query, as in SQL. `WITH RECURSIVE` is accepted at the top. No name is reserved for Mergus, and none is asked for or
   given: a file that has `_step1` keeps it, as a name like any other.
3. MG-REQ-0630.3: looking at a part (MG-REQ-0625) computes that expression with those it reads. A recursive one is computed
   whole.
4. MG-REQ-0630.4: the text changes only when the person asks, with `mergus fmt`, its button, or a rename
   that shows the lines first (MG-REQ-0387.5). Saving, running and publishing keep it byte by byte.
5. MG-REQ-0630.5: everything in DuckDB that transforms data is accepted: `LIMIT`, `SAMPLE`, `PIVOT`, `UNPIVOT`, `QUALIFY`, `ASOF`, windows, `random()`
   and any other. What is refused is what does not transform: more than one statement (MG-REQ-0601), creating, changing
   or deleting a table, extensions, settings and secrets (MG-REQ-0308), and files, the network or databases outside the
   project, which come in by a connection (MG-REQ-0374). The error says which of these it is and what to do.

- Kind: behavior
- Verify: test `mg_req_0630_sql_model_runs_as_written`
- Phase: 0.11
- Depends: MG-REQ-0387, MG-REQ-0388, MG-REQ-0671
- Decision: 0189
