---
id: model-parameters
title: Run parameters and project parameters, typed, in both languages
crate: mergus-project
phase: "0.9"
status: draft
depends_on: [model-sql, model-python, project-project-toml]
---

# Parameters

A parameter is a value a model reads without writing it in its code. Mergus gives the values
of a run; the user declares the values of the project. Each language receives them its own
way, with no syntax of Mergus: a named parameter of DuckDB (`$country`) in SQL and, from phase 0.11, a
variable of DuckDB (`getvariable('country')`) in Python; until then it is an argument of the function. A parameter is always a value, never the name of a table or a
column.

```toml
# project.toml
[parameters]
country = "PE"
threshold = 1000
fiscal_start = 2026-04-01
countries = ["PE", "BO", "CL"]

[environments.dev.parameters]
country = "BO"
```

```sql
SELECT * FROM sales
WHERE country = $country AND amount > $threshold AND sale_date <= month_end($run_date, -2)
```

```python
# Until phase 0.11
def sales_closed(sales: pl.LazyFrame, country: str, run_date: date) -> pl.LazyFrame:
    return sales.filter((pl.col("country") == country) & (pl.col("sale_date") <= run_date))
```

```python
# From phase 0.11
import duckdb

duckdb.sql("FROM sales WHERE country = getvariable('country') AND sale_date <= getvariable('run_date')")
```

| Run parameter | Value | DuckDB type | Python type |
|---|---|---|---|
| `run_date` | The date of the run's start time in UTC | `DATE` | `datetime.date` |
| `run_time` | The run's start time in UTC | `TIMESTAMP` | `datetime.datetime`, no time zone |
| `period_start` | Start of the period recomputed (MG-REQ-0652), incremental models only | `TIMESTAMPTZ` | `datetime.datetime` in UTC |
| `period_end` | End of that period, excluded | `TIMESTAMPTZ` | `datetime.datetime` in UTC |

| TOML value | DuckDB type | Python type |
|---|---|---|
| string | `VARCHAR` | `str` |
| integer | `BIGINT` | `int` |
| float | `DOUBLE` | `float` |
| boolean | `BOOLEAN` | `bool` |
| local date | `DATE` | `datetime.date` |
| local date-time | `TIMESTAMP` | `datetime.datetime`, no time zone |
| offset date-time | `TIMESTAMPTZ` | `datetime.datetime` in UTC |
| array of one of these, all of one type | that type followed by `[]` | `list` of that type |

### MG-REQ-0693 · Project parameters are declared in project.toml

The table `[parameters]` of `project.toml` MAY declare parameters. Each key MUST be a name of
MG-REQ-0305 and each value a literal of the type table, which gives the parameter its type:

1. MG-REQ-0693.1: a key equal to a run parameter, an inline table, an array of arrays, an
   empty array, an array whose values differ in type and a local time are each a validation
   error with the next free `MG-06xx` code and exit code 1, naming the file, the line and
   the key.
2. MG-REQ-0693.2: from phase 0.9, `[environments.<name>.parameters]` MAY give another value
   to a declared parameter (MG-REQ-1206). A key that `[parameters]` does not declare, and a
   value of another type, are each a validation error with its own next free `MG-06xx` code
   and exit code 1 that names the environment, the key and both types.
3. MG-REQ-0693.3: a model, a raw table, a seed, a step of a `.py` model or a macro named like
   a parameter is a validation error with the next free `MG-06xx` code and exit code 1 that
   names both. The run parameters count as parameters. The name of a raw table or a seed is the
   one a step gives it, such as `erp__orders`. From phase 0.11 only a macro is refused: `$name` and
   `getvariable('name')` cannot be taken for a table or for a variable of Python.
4. MG-REQ-0693.4: the value a run uses is the environment's, else the one of `[parameters]`.
   No command that writes a table can change it (MG-REQ-0697).
5. MG-REQ-0693.5: a parameter is a setting, never a secret: a value MUST NOT be a secret
   reference, and MG-REQ-0320 applies to it.

- Kind: behavior
- Verify: test `mg_req_0693_project_parameters_typed`
- Decision: 0129, 0189

### MG-REQ-0694 · A SQL step names a parameter with $

A DuckDB step MUST read a parameter as a named parameter of DuckDB, `$<name>`, bound at
execution (MG-REQ-0603), never written into the text:

1. MG-REQ-0694.1: the names a step may use are the run parameters, and the project's
   parameters. `$period_start` and `$period_end` only in an incremental model with
   `partition_by`. Another name is a validation error with the next free `MG-06xx` code and
   exit code 1 that names the step, the line and the closest name, and lists the parameters
   the step may use.
2. MG-REQ-0694.2: to obtain the step's schema (MG-REQ-0604), each parameter is bound to a
   value of its type, so a type that does not fit is DuckDB's error, raised at validation.

- Kind: behavior
- Verify: test `mg_req_0694_sql_parameters_named_and_bound`
- Decision: 0129
- Depends: MG-REQ-0603

### MG-REQ-0695 · A Polars step receives a parameter as an argument

A step of a `.py` model MUST receive a parameter as the argument of the same name, holding
the Python value of the type table. The name of a parameter is resolved before the names of
MG-REQ-0614:

1. MG-REQ-0695.1: Mergus passes the values to the child with its inputs (MG-REQ-0679); never
   through its environment, its command line or a file.
2. MG-REQ-0695.2: an argument may carry an annotation. When it is one of `str`, `int`,
   `float`, `bool`, `date`, `datetime`, `list[...]` of these, their names qualified by
   `datetime.` or `typing.`, or `pl.LazyFrame`, and it does not fit what the argument
   receives, the step is a validation error with the next free `MG-06xx` code and exit code
   1 that names the step, the argument, the annotation and the type received. Other
   annotations are not checked. An annotation fits the type of the same name alone, with one
   exception: `float` also takes an integer. So `int` takes no `bool` and `date` no `datetime`,
   which Python would accept and Polars computes otherwise; the items of a `list[...]` too.
3. MG-REQ-0695.3: `period_start` and `period_end` are rejected outside an incremental model
   with `partition_by`, as MG-REQ-0694.1 says.

From phase 0.11 a `.py` model reads a parameter as a variable of DuckDB, `getvariable('<name>')`, in its queries or
with a query of its own (MG-REQ-0621.6). The value and .1 and .3 do not change; .2 no longer applies.

- Kind: behavior
- Verify: test `mg_req_0695_polars_parameters_as_arguments`
- Decision: 0129, 0158, 0187
- Depends: MG-REQ-0614, MG-REQ-0679

### MG-REQ-0696 · A project parameter enters the fingerprint of its users

The fingerprint's `parameters` (MG-REQ-0743) of a model MUST hold each project parameter it
reads, name to `{"type", "value"}`: its DuckDB type, such as `DATE`, and its value as canonical
JSON (MG-REQ-0208), dates and times as their RFC 3339 text. The type is there because the text
`2026-04-01` and that date, or `1` and `1.0`, are one value in JSON and give different results.
Changing a parameter MUST change only the fingerprints of the models that read it, and of their
dependents through their inputs.

- Kind: behavior
- Verify: test `mg_req_0696_parameter_changes_refingerprint_readers_only`
- Decision: 0129, 0158

### MG-REQ-0697 · Another value only where nothing is published

`mergus preview` and `mergus dev` MUST accept `--param <name>=<value>`, any number of times,
to compute with another value of a project parameter, and every command that writes a
table MUST refuse it:

1. MG-REQ-0697.1: the value is read as a TOML value and must have the parameter's type; an
   unknown name or another type fails with the next free `MG-06xx` code and exit code 1.
2. MG-REQ-0697.2: `run`, `backfill` and `promote` refuse `--param` as an unknown option,
   with `MG-1301`, so a published table always takes its values from `project.toml`.
3. MG-REQ-0697.3: the output of `preview` names the value of every parameter it used and
   where it came from: `mergus`, `project.toml`, `environment <name>` or `--param`.

- Kind: behavior
- Verify: test `mg_req_0697_param_only_where_nothing_publishes`
- Decision: 0129

### MG-REQ-0698 · Parameters are listed

`mergus ls --parameters` MUST list every parameter a step may use: the run parameters and
the project's, each with its type, its value for the selected environment and its origin,
and the models that read it. With `--json` it emits the same in its `run_finished`
(MG-REQ-0265). The run parameters have fixed descriptions, the column "Value" of the run table
above.

- Kind: behavior
- Verify: test `mg_req_0698_parameters_listed`
- Decision: 0129
