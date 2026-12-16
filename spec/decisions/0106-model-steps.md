# 0106 · Models are steps of one dialect each; phase 0.9 is theirs; Reach moves to 0.12

- Status: accepted; superseded in part by 0128 (one language per model, Polars models as
  functions, no `.py` form of DuckDB steps)
- Date: 2026-12-13
- Context for: `model/steps.md`, `model/python.md`, MG-REQ-0377, MG-REQ-1205, MG-REQ-1308,
  MG-REQ-1408, roadmap phases 0.9 to 0.12, #650

## Context
Phase 0.4 shipped Python models in which every step is a function: the user writes `def`,
parameters and `return`, and must know which kind of return selects which engine. The owner
reviewed how a user writes transformations and set these requirements:

- the user never writes a function, a class or a variable of their own, and never an import;
- each step is written in one dialect, DuckDB SQL or Polars, never a mix;
- a model that interleaves both engines stays in one file, whatever its number of steps;
- a DuckDB step is plain SQL, with no wrapper name to remember;
- every step shows its result on all rows, never on a sample, as the user works;
- a step can read only the project: earlier steps, models, raw tables and seeds.

## Decision
- A model is an ordered list of steps (MG-REQ-0671 to MG-REQ-0680). Each step has a name,
  `_step<N>` until the user names it, an engine and a text. Each step reads the one before
  it. The last step is the model.
- One file per model. All steps DuckDB: a `.sql` file whose top-level common table
  expressions are the steps. Any Polars step: a `.py` file of assignments, where a DuckDB
  step is `duckdb.sql("""…""").pl(lazy=True)`. Mergus writes the imports and that code, and
  converts between the two forms without loss. The file is a notation: Mergus reads it and
  never executes it.
- A Polars step is one expression of the Polars library, checked on the syntax tree. The
  whole library is allowed except what reads or writes outside the project, what collects
  data, and what takes Python functions (`map_elements`, `map_batches`, `pipe`).
- The fingerprint counts the steps, not the file, so changing the file form recomputes
  nothing.
- `preview`, `dev` and the UI compute every step on all rows; `dev-*` environments receive
  every raw row, masked, instead of a 1% sample (MG-REQ-1205).
- The rules of the function form, MG-REQ-0611 to MG-REQ-0619, are retired. Mergus has no
  1.0 release yet, so the function form is replaced, not kept beside the new one.
- Phases: steps are a theme of their own (MG-REQ-1789) and come before anything written
  against the model file form. Phase 0.9 becomes "Write step by step". The UI stays 0.10 and
  Harden stays 0.11, the number that shipped outputs and tests name. Reach, the former 0.9,
  becomes 0.12, so its documentation site, agent guide and MCP adapter describe the final
  form.

- Polars steps run in a Python environment that Mergus creates with `uv` in the user cache,
  with the Python and Polars versions pinned by each Mergus version: the latest stable ones
  on the freeze date (MG-REQ-0681 to MG-REQ-0683, MG-REQ-1545). The Python of the machine
  and the project's `.venv` are no longer used, so the user installs nothing and every
  machine computes with the same Polars. `mergus python` shows, creates and removes it.

## Alternatives rejected
- The Python of the machine, as Power BI does, or a server the user runs, as Tableau Prep
  does with TabPy: results depend on each machine and the user must install Python.
- One environment per project, as Meltano does per plugin: the user picks no package, so
  one environment per Mergus version serves every project.
- Always the newest Polars: Polars removes deprecated behavior at each major version, about
  every six months, so a step could change its result with no change in the project.
- Keep functions and generate them from the UI only: the file a user opens would still need
  functions.
- One file per run of same-engine steps: thirty interleaved steps would give fifteen files.
- A helper such as `duckdb_sql(...)` or the relation API (`.query("self", …)`,
  `.project(...)`): a name to remember, and not plain SQL.
- Allowing variables and helper functions inside a Polars step: it turns a transformation
  into a program, and the check on the syntax tree could no longer bound what a step does.

## Consequences
- The first Polars step on a machine downloads `uv`, Python and Polars. An offline machine
  needs `mergus python install` beforehand; an offline installer is not specified.
- The UI settings get a Python section when the UI rules of phase 0.10 are planned.
- Phase 0.9 changes the implementation of rules already tested: MG-REQ-0602 and
  MG-REQ-0631.2 gain a sentence, and the tests of MG-REQ-0611 to MG-REQ-0619 are removed
  when their replacements land. The issues of phase 0.9 must name them.
- A `.sql` model whose top-level common table expressions do not form a chain is rejected
  from phase 0.9; the fix is to nest them in a step. The release notes of 0.9.0 must say so
  and show the conversion of a function-form model.
- `lib/*.py` modules are no longer imported by models. Shared SQL stays in macros
  (MG-REQ-0641). Shared Polars code has no form yet.
- Step names appear in plans and reports where function names did.
- Tested with DuckDB 2.0.1 and Polars 2.2.0: `duckdb.sql(...).pl(lazy=True)` returns a
  LazyFrame; four interleaved steps over 5 million rows run on one connection, step by step
  against disk, in about one second; a syntax-tree allowlist rejects imports, functions,
  lambdas, loops and other calls without executing anything.
