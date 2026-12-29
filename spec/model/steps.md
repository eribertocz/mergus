---
id: model-steps
title: Model steps, one language per model
crate: mergus-project
phase: "0.9"
status: draft
depends_on: [project-layout, model-sql]
---

# Model steps

A model is a list of steps written in one language. Each step is one transformation and starts
from the step before it. A `.sql` model is DuckDB SQL: its steps are its top-level common table
expressions, and Mergus writes and names them. A `.py` model is Polars: its steps are the
public functions of `model/python.md`, written by the user. A model never mixes the two
languages; models of either language read each other (decision 0128).

```sql
-- models/work/sales/sales_by_customer.sql
-- Parse the date
WITH _step1 AS (
    SELECT *, try_strptime(date_text, '%d/%m/%Y')::DATE AS sale_date
    FROM erp__sales
),
_step2 AS (
    SELECT * FROM _step1 WHERE amount > 0
)
SELECT customer, SUM(amount) AS total
FROM _step2
GROUP BY ALL
```

A `.sql` model file is a notation that Mergus reads; it can be pasted into DuckDB as is. From phase 0.10 there are no steps:
a model is the code of the person, whole (MG-REQ-0671.6, MG-REQ-0610, MG-REQ-0630).

### MG-REQ-0671 · A model is an ordered list of steps

Every model MUST be an ordered list of one or more steps of one engine: `duckdb` for a
`.sql` model, `polars` for a `.py` model. Each step has a name, a text and an optional title.
The output of the last step is the model:

1. MG-REQ-0671.1: in a `.sql` file, each top-level common table expression is a step, in the
   order written, and the final `SELECT` is the last step. A `.sql` file without a top-level
   `WITH` is a model of one step. A common table expression written inside a step belongs to
   that step and is not a step.
2. MG-REQ-0671.2: in a `.py` file, the steps are the public functions of MG-REQ-0612, in the
   order written, and the last step is the function of MG-REQ-0615. From phase 0.10 a `.py` model
   is one step, its whole code (MG-REQ-0610), and what follows on names is for `.sql` models.
3. MG-REQ-0671.3: a top-level `WITH RECURSIVE` is a validation error with the next free
   `MG-06xx` code and exit code 1, with the fix "write the recursive expression inside a
   step". From phase 0.10 it is accepted (MG-REQ-0630.2).
4. MG-REQ-0671.4: a file with no step is a validation error with the next free `MG-06xx` code
   and exit code 1. Its message says that a model needs at least one step.
5. MG-REQ-0671.5: the title of a step is the block of comment lines written directly before
   it, without the comment marker (`--` or `#`). Comments inside a step's text belong to the
   text.
6. MG-REQ-0671.6: from phase 0.10 no model is a list of steps, in the screens or inside Mergus. A model of either
   language is its whole code, planned, run and stored as one: where a published contract has steps, there is one, named
   as the model. .1, .2 and .5 only find the parts that a person asks to look at (MG-REQ-0625); a run does not
   read them, and none of them can stop it.

- Kind: behavior
- Verify: test `mg_req_0671_model_is_ordered_steps`
- Decision: 0106, 0128, 0189

### MG-REQ-0672 · Step names

Every step MUST have a name that is unique in its model. In a `.sql` model Mergus MUST name
a step `_step<N>`, where N is its position counted from 1, until the user names it. The steps
of a `.py` model are named by their functions (MG-REQ-0612):

1. MG-REQ-0672.1: a name the user gives matches `^[a-z][a-z0-9_]*$`, differs from every other
   step of the model, and differs from every model, raw table and seed of the project as
   code names them (MG-REQ-0307). Names starting with `_step` are reserved for Mergus.
2. MG-REQ-0672.2: the last step is always named `_step<N>`. In a `.sql` file its name is not
   written. The user renames the result by renaming the model.
3. MG-REQ-0672.3: a step named `_step<M>` at a position other than M is a validation error.
   So are a name that breaks MG-REQ-0672.1 and a name used twice. Each has its own next free
   `MG-06xx` code and exit code 1, and names the file, the line and the expected name.

- Kind: behavior
- Verify: test `mg_req_0672_step_names_checked`
- Until: 0.10 (replaced by MG-REQ-0630, decision 0189)
- Decision: 0106, 0128

### MG-REQ-0673 · The Python form

- Status: retired
- Reason: a `.py` model is Polars only and written as functions (MG-REQ-0612, MG-REQ-0687);
  it never holds DuckDB steps. Decision 0128.
- Kind: behavior
- Verify: test `mg_req_0673_python_form_holds_only_steps`
- Decision: 0106, 0128

### MG-REQ-0674 · A DuckDB step is one query

The text of a DuckDB step MUST be exactly one query statement, as MG-REQ-0601 defines.
MG-REQ-0307, MG-REQ-0308, MG-REQ-0373 and MG-REQ-0374 apply to each DuckDB step. Run
parameters are bound (MG-REQ-0603), and Mergus obtains the step's output schema by preparing
it (MG-REQ-0604).

- Until: 0.10 (replaced by MG-REQ-0630, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0674_duckdb_step_is_one_checked_query`
- Decision: 0106

### MG-REQ-0675 · A Polars step is one Polars expression

- Status: retired
- Reason: a Polars step is a Python function that may use helpers, variables, classes and
  `lib/` (MG-REQ-0612, MG-REQ-0618); the child process is confined instead (MG-REQ-0689).
  Decision 0128.
- Kind: behavior
- Verify: test `mg_req_0675_polars_step_is_one_expression`
- Decision: 0106, 0128

### MG-REQ-0676 · Each step starts from the one before

Every step of a `.sql` model after the first MUST read the step directly before it. A step
MAY also read earlier steps, models, raw tables and seeds, and nothing else. The steps of a
`.py` model read what their parameters name (MG-REQ-0614), and from phase 0.10 every model reads its declared
inputs (MG-REQ-0388):

1. MG-REQ-0676.1: a name in a step resolves to an earlier step of the same model, a model, a
   raw table or a seed, in that order. Raw tables and seeds are named without the schema:
   `erp__sales` for `raw.erp__sales`, `seed__countries` for `raw.seed__countries`.
   The name with its schema, `raw.erp__sales`, stays valid too (MG-REQ-0373.2) and always
   names the raw table or the seed. From phase 0.10 the names of MG-REQ-0388 are the only ones (MG-REQ-1546);
2. MG-REQ-0676.2: the first step MAY read no project relation, as a constant or the table
   functions of MG-REQ-0374.2 (`range`, `generate_series`, `unnest`) do.
3. MG-REQ-0676.3: a step that does not read the step before it, and a step that names
   itself or a later step, are each a validation
   error with its own next free `MG-06xx` code and exit code 1. Each names the file, the
   step, the line and the name the step is expected to read.
   From phase 0.10 this does not apply: a common table expression reads and is read as in any SQL.
4. MG-REQ-0676.4: an unresolved name is the error of MG-REQ-0307. The closest match is the
   known name with the smallest edit distance (Levenshtein), ties broken by name order. A
   name farther than 3 edits from every known name gets no suggestion.
5. MG-REQ-0676.5: the references of a model, for MG-REQ-0375, are the models its steps name.
   The line of a reference is the line of the name in the step.

- Until: 0.10 (replaced by MG-REQ-0388, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0676_steps_chain_and_resolve`
- Decision: 0106, 0128, 0143, 0171, 0187, 0189, 0201

### MG-REQ-0677 · One canonical form of a `.sql` model

Mergus MUST write a `.sql` model in one form. The same list of steps MUST always give the
same bytes, and reading a written file MUST give back the same names, texts and titles:

1. MG-REQ-0677.1: `mergus fmt` and every step operation of MG-REQ-0377 write this form.
   Mergus never rewrites a `.py` model.
2. MG-REQ-0677.2: a step's text is stored without its common leading indentation and without
   trailing blank lines, and is written indented by four spaces, between `<name> AS (` and
   `)`, each on its own line, the first after `WITH` and the others after a comma; the last
   step is written bare, without a final `;`. Lines end with LF. A line that starts inside a
   string literal, a dollar-quoted text or a quoted name is kept byte by byte and does not
   count for the common indentation.
3. MG-REQ-0677.3: a title is written directly before its step, each line after `-- `.
4. MG-REQ-0677.4: validation accepts a file written by hand with any layout that gives the
   same syntax tree. Two files of one model, `.sql` and `.py`, are a validation error with
   the next free `MG-06xx` code and exit code 1, until phase 0.10.
5. MG-REQ-0677.5: a column list and `MATERIALIZED` or `NOT MATERIALIZED` belong to their step
   and are kept: `<name>(<columns>) AS NOT MATERIALIZED (`. The step operations keep them when
   they edit, rename or move the step; a new step has none.
6. MG-REQ-0677.6: no comment is lost. A comment outside every step's text joins the title of
   the step that follows it, in the order written, one `-- ` line for each of its lines (`--`
   alone for an empty one); a `/* */` comment there is written the same way. A comment after
   the last step belongs to the text of the last step.
7. MG-REQ-0677.7: before it writes, Mergus reads the new text back. When its steps differ from
   the ones it was given, or, for `mergus fmt`, its code (MG-REQ-1204.1) differs from that of
   the file, it writes nothing and ends with an internal error.

- Kind: behavior
- Verify: test `mg_req_0677_sql_steps_round_trip`
- Decision: 0106, 0128, 0143, 0201

### MG-REQ-0699 · fmt of SQL models

`mergus fmt [--check] [--dry-run] [--json]` MUST rewrite every `.sql` model of the project in
the form of MG-REQ-0677, and touch nothing else. From phase 0.14 it also formats the TOML files
(MG-REQ-0355):

1. MG-REQ-0699.1: when the `.sql` models of the project have an error that `validate` reports,
   it reports every one, with its code and exit code, and writes no file;
2. MG-REQ-0699.2: it writes only the files that change, prints the path of each, and ends with
   0. It asks for no confirmation. Run again, it changes nothing;
3. MG-REQ-0699.3: `--dry-run` lists the files it would change, writes none and ends with 0.
   `--check` does the same and ends with 1 when there is one, with no diagnostic. Both together
   fail with `MG-1301`;
4. MG-REQ-0699.4: with `--json` it prints one object with `changed`, the paths relative to the
   project root, with `/`, sorted (MG-REQ-0261.1).

- Kind: behavior
- Verify: test `mg_req_0699_fmt_writes_the_canonical_form`
- Depends: MG-REQ-0677
- Decision: 0143

### MG-REQ-0678 · The code of a model

For the fingerprint (MG-REQ-0711) and the definition hash, the code of a `.sql` model MUST
be the code of MG-REQ-1204.1 and the code of a `.py` model the code of MG-REQ-1204.2 with
its `lib` entries (MG-REQ-0618.2). The layout, the comments and the titles of a `.sql` model
MUST NOT change its fingerprint. From phase 0.10 neither do those of a `.py` model (MG-REQ-0624), nor the documentation, checks, examples and marks of a declaration: only what changes its table enters.

- Kind: behavior
- Verify: test `mg_req_0678_fingerprint_ignores_sql_layout`
- Decision: 0106, 0128

### MG-REQ-0679 · A Polars model runs in one child process, fed by streams

Mergus MUST plan and run a `.py` model in a Python child process started through the Python
port, in the environment of MG-REQ-0681 and confined as MG-REQ-0688 says. DuckDB alone
reads and writes the stores: every input reaches the child, and the result leaves it, as
Arrow record batches over pipes between the two processes:

1. MG-REQ-0679.1: Mergus copies the model file and the project's `lib` directory into the
   child's working directory (MG-REQ-0679.4). The child imports the copy of the model file,
   with the copy of `lib` first on `sys.path`; errors and tracebacks name the project's
   files, never the copies. The child calls each step with one keyword argument per
   parameter (MG-REQ-0614). A parameter that names a step receives that step's LazyFrame; a
   parameter that names a model, a raw table or a seed receives a LazyFrame that reads the
   input from its pipe.
2. MG-REQ-0679.2: for planning, each input is an empty LazyFrame with the input's schema,
   and the child sends back the schema of the result and the columns of each input that the
   optimized plan reads. Planning starts the child once per model and reads no data.
3. MG-REQ-0679.3: for execution, Mergus sends each input in batches, with only the columns
   of MG-REQ-0679.2 (MG-REQ-0632), and reads the result in batches. Neither process holds a
   whole input or the whole result in memory because of the transfer, and no input or
   result is written to a file for it. The result file every model of a run has in the work
   directory (MG-REQ-0705) stays: Mergus reads and writes it, not the child.
4. MG-REQ-0679.4: the child's working directory is the model's own directory under the
   run's work directory (MG-REQ-0503), fresh for each model and each run. What Polars spills
   when an operation does not fit its memory share (MG-REQ-1501), and an input the plan
   reads more than once, are temporary files of that directory only. Mergus deletes the
   directory when the model ends, whether it succeeds or fails; the user never deletes it,
   and nothing in it is a project file or a table.
5. MG-REQ-0679.5: a file that cannot be loaded, because importing it raises or a step is
   not in the module, is the error `MG-0628`, with exit code 1,
   that names the model, the file, and the exception's type and message. An exception in a
   step or while its result is computed, and a result that is not a LazyFrame, are
   the error `MG-0627`, with exit code 1, that names
   the model, the step, and the exception's type and message. From phase 0.10 the child calls the one function
   of MG-REQ-0610; the errors name the line in place of the step.
6. MG-REQ-0679.6: a segment of a `.py` model has the transport `arrow` and the level
   `subprocess` in the plan (MG-REQ-0747).

From phase 0.10 the child runs in the Python of MG-REQ-0627, not confined (MG-REQ-0628), its inputs are the arguments of MG-REQ-0610.1, read
as many times as the code wants, `files/` in its working directory is that of MG-REQ-0628.1, and its result is any object of MG-REQ-0610.1. Planning does not
start it: the columns are the declared ones, and the function receives all of them. The exception of .5 is subject to MG-REQ-1038.2.

- Kind: behavior
- Verify: test `mg_req_0679_polars_model_streamed_through_child`
- Decision: 0106, 0128, 0187, 0189, 0201
- Depends: MG-REQ-0006, MG-REQ-0688

### MG-REQ-0680 · Preview of any step on all rows

`mergus preview <model> [--step <name>]` MUST show the output of the named step, or of the
last step, computed in work on all the rows of its inputs, never on a sample. It works the
same for a gold model and an intermediate one, in either language. It MUST never publish:

1. MG-REQ-0680.1: the output is the step's columns with their types, its row count, and its
   rows. The rows are read on demand, `--limit <n>` (default 100) from `--offset <n>`
   (default 0), without loading the rest. It loads no raw: it reads raw as the last loads
   left it (until phase 0.10). A step before the last whose type cannot cross between models previews without
   an error, because a run accepts it: its type is named, and its values are text, as the
   engine writes them. Its result is not kept for reuse.
2. MG-REQ-0680.2: a step that fails gives the error of that step: the model, the step, the
   engine's message with the value that failed when the engine gives it (from phase 0.10 as MG-REQ-1038.2 allows), and exit code 1.
   The steps after it are not computed.
3. MG-REQ-0680.3: the result of a step is kept in work under the fingerprint of the steps up
   to it and of their inputs. A later preview reuses it when that fingerprint is unchanged,
   so a change to a step recomputes only that step and the ones after it. In a `.py` model
   that fingerprint is the model's own, so any change of the file recomputes its steps. From phase
   0.10 the option is `--part` (MG-REQ-0625), and a preview reads the last complete raw (MG-REQ-0757.2).
4. MG-REQ-0680.4: with `--json` the command emits the same content in its `run_finished`
   (MG-REQ-0010, MG-REQ-0265).
5. MG-REQ-0680.5: from phase 0.10, `--at <version>` (MG-REQ-0552.3) computes the model as its code is now with every table it reads as it was in that version. The output says its number and its date. A table that was not there yet is an error that names it.

- Kind: behavior
- Verify: test `mg_req_0680_preview_step_on_all_rows`
- Decision: 0106, 0128, 0201
