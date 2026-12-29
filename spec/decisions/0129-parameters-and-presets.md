# 0129 · Typed parameters in both languages; preset functions in DuckDB and Polars

- Status: superseded by 0201
- Date: 2026-12-16
- Context for: `model/parameters.md`, `model/presets.md`, MG-REQ-1206.1, MG-REQ-1428,
  MG-REQ-1429, roadmap phases 0.9 and 0.10, #735. Extends decisions 0051 and 0128.

## Context
Decision 0051 gave SQL models three run parameters and refused any other name. A Polars
model had no way to read them, and a project had no way to declare a value of its own, such
as a country or a threshold, nor to change it per environment. The owner asked how dbt and
SQLMesh do it, keeping their good parts, and set these requirements:

- nothing is invented: DuckDB's named parameters in SQL, plain Python arguments in Polars;
- parameters are typed, simple to write and to read;
- a user who does not know `$run_date` exists must find it;
- a cut such as "up to the end of the month before last" is built from the run date and a
  function, with standard SQL or Python, and Mergus offers the common functions ready made,
  in both languages, for the user to use, edit or replace.

dbt sets variables in YAML and on the command line and renders them into the text with
Jinja; its Python models cannot read them directly. SQLMesh has run-time date macros, global
and per-gateway variables written `@VAR`, and `context.var()` in Python. Both substitute
text, both add syntax of their own, and a value given on the command line changes what is
published.

## Decision
- Run parameters stay `run_date`, `run_time`, `period_start` and `period_end`, with fixed
  types. Project parameters are declared in `[parameters]` of `project.toml`; the TOML value
  gives the type, and an environment may change the value, never the type (MG-REQ-0693).
- SQL reads `$name`, bound (MG-REQ-0694). Python receives the argument of the same name,
  with an optional annotation that is checked (MG-REQ-0695). No import, object or function of
  Mergus.
- A parameter is a value only, never a name; never a secret.
- A project parameter enters the fingerprint of the models that read it (MG-REQ-0696).
- Another value is tried only by `preview` and `dev`; commands that write tables refuse
  `--param`, so a published table always matches `project.toml` (MG-REQ-0697).
- Parameters are listed by `mergus ls --parameters` and in the editor, with `$` completion
  (MG-REQ-0698, MG-REQ-1429).
- Seventeen preset functions ship in two forms with one name and one signature: DuckDB
  macros copied into `macros/mergus.sql` and Python functions returning Polars expressions
  copied into `lib/mergus.py` (MG-REQ-0690, MG-REQ-0691). A test proves both forms equal on
  generated values (MG-REQ-0692). `mergus macro` of decision 0128 becomes `mergus preset`.

## Alternatives rejected
- Jinja or `@VAR`: text substitution and a syntax of Mergus.
- A `--vars` option on `run`: the published result would depend on who started the run.
- One run parameter per date cut (`$end_of_last_month`…): the list never ends, and every
  company cuts differently.
- An object or function of Mergus to read parameters in Python, as SQLMesh's
  `context.var()`: the model would import Mergus and stop being plain Python.
- Presets in DuckDB only: a user of Polars would write them again, with other names.

## Consequences
- Tested on 2026-12-16 with DuckDB 2.0.1 and Polars 2.2.0, outside the repository: the
  parameter types of the type table; a typed macro refusing a text; the 17 presets compared
  on 20,000 generated dates, 7 offsets, 12 first months, edge texts and numbers, equal in all
  76 comparisons; `workdays_between` equal to a day-by-day count on 3,000 pairs. Three
  differences were found and removed: DuckDB's `greatest` ignores `NULL`, `age()` counts
  negative ages differently, and `trim` removes only spaces. `title_case` still differs on
  `ß`, `İ` and ligatures, and MG-REQ-0692.4 names it.
- A "yesterday" preset was left out: `$run_date - 1` is plain DuckDB. Holidays are a table.
- A run parameter is not yet part of a model's fingerprint (`parameters` is `{}` in the
  planner); a model that reads `$run_date` and whose inputs did not change may be skipped.
  This is not changed here; it is a finding to raise on its own.
