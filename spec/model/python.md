---
id: model-python
title: Polars models written as Python functions
crate: mergus-project
phase: "0.4"
status: draft
depends_on: [project-layout, model-sql]
---

# Python models

From phase 0.10 a Python model is one function (MG-REQ-0610). What is below, with a function for each step and `lib/`, is of 0.9; the reading
without running stays.

A `.py` model is a Polars model written as Python functions. Every public function is a
step; its parameters name what it reads; the function named like the file is the model. The
user may write helper functions, variables and classes, and share code in `lib/`. A `.py`
model is Polars only (MG-REQ-0687, decision 0128); SQL is written in `.sql` models.

```python
# models/work/sales/sales_by_segment.py
import polars as pl
from text import clean_name            # lib/text.py

RATE_SCALE = 4

def in_usd(fact_sales, exchange_rates):
    joined = fact_sales.join(exchange_rates, on="date")
    return joined.with_columns(
        (pl.col("amount") * pl.col("rate")).round(RATE_SCALE).alias("amount_usd")
    )

def sales_by_segment(in_usd):
    return (
        in_usd.with_columns(clean_name("segment"))
        .group_by("segment")
        .agg(pl.col("amount_usd").sum())
    )
```

### MG-REQ-0611 · Read without importing

Mergus MUST read a `.py` model by parsing its syntax tree, without importing or executing
it, to find its functions, parameters, return kinds and literal SQL:

1. MG-REQ-0611.1: a syntax error in a model file or in a `lib/*.py` file is a validation error
   with the next free `MG-06xx` code and exit code 1. It names the file, the line and the
   column, and gives Python's message.

From phase 0.10 it is read to find the function that the declaration names with its arguments, the block of PEP 723 and what gives a warning, in the model and its `includes`.

- Kind: behavior
- Verify: test `mg_req_0611_python_parsed_not_imported`
- Decision: 0201

### MG-REQ-0612 · Every public function is a step

Every top-level function whose name does not start with `_` MUST be a step. Functions
starting with `_` are private helpers:

1. MG-REQ-0612.1: only functions defined at the top level of the file count; nested functions
   and methods are not steps. Steps keep their order in the file. A public `async def` is a
   validation error with the next free `MG-06xx` code and exit code 1.

- Until: 0.10 (replaced by MG-REQ-0610, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0612_public_functions_are_steps`

### MG-REQ-0613 · The return decides the engine

- Status: retired
- Reason: replaced by MG-REQ-0687; a `.py` model is Polars only, so its return no longer decides the engine.
- Kind: behavior
- Verify: test `mg_req_0613_return_kind_selects_engine`
- Decision: 0128

### MG-REQ-0614 · Parameter names wire the steps

Each parameter name MUST resolve to another step of the same file, a model, a raw table or a
seed, in that order of precedence. Raw tables and seeds are named without the schema:
`erp__sales` for `raw.erp__sales`, `seed__countries` for `raw.seed__countries`. An unresolved name is an error naming the closest match:

1. MG-REQ-0614.1: the closest match is the known name with the smallest edit distance
   (Levenshtein), ties broken by name order. A name farther than 3 edits from every known name
   gets no suggestion. The error has the next free `MG-06xx` code and exit code 1.
2. MG-REQ-0614.2: a `*args` or `**kwargs` parameter, a positional-only parameter (before `/`,
   since Mergus passes every input by keyword) and a cycle between steps of one file are
   each a validation error with its own next free `MG-06xx` code and exit code 1. A step's
   parameter never resolves to the step itself. A default value is allowed and never used,
   because Mergus passes every parameter.

- Until: 0.10 (replaced by MG-REQ-0610, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0614_parameters_resolve_inputs`

### MG-REQ-0615 · The function named like the file is the result

The step whose name equals the file stem MUST be the model's result, wherever it is written
in the file. A file without it MUST be an error stating the missing function name:

1. MG-REQ-0615.1: the error has the next free `MG-06xx` code and exit code 1. Its message names
   the file and the expected definition, `def <stem>(...)`.

- Until: 0.10 (replaced by MG-REQ-0610, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0615_result_function_required`

### MG-REQ-0616 · Steps return recipes, never data

A Polars step MUST NOT call `.collect()`, `.fetch()` or convert to eager data. Mergus MUST
reject it with the fix ("return the LazyFrame"):

1. MG-REQ-0616.1: the eager calls are the methods `collect`, `collect_async`, `fetch`,
   `to_pandas`, `to_arrow` and `to_dicts`, and `DataFrame(...)` called on the name `polars`
   is imported as. Any of them anywhere in a model file, private helpers included, is a
   validation error with the next free `MG-06xx` code and exit code 1, naming the line and
   giving the fix.

- Until: 0.10 (replaced by MG-REQ-0610, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0616_collect_rejected`

### MG-REQ-0617 · Polars schema from empty frames

- Status: retired
- Reason: replaced by MG-REQ-0679; a Polars model is fed and read by Arrow streams, with no handoff file.
- Kind: behavior
- Verify: test `mg_req_0617_polars_planned_with_empty_frames`
- Decision: 0128

### MG-REQ-0618 · Shared code lives in lib

Reusable Python MUST live in `lib/*.py`, and be imported normally. Mergus MUST include the
imported modules in the fingerprint of the models that import them:

1. MG-REQ-0618.1: `lib` is first on the child's `sys.path` (MG-REQ-0679.1), so `lib/helpers.py`
   is imported as `helpers`. An absolute import whose first name part is the stem of a
   `lib/*.py` file imports that module. Lib modules are read without importing them, as
   models are (MG-REQ-0611), to follow their own lib imports.
2. MG-REQ-0618.2: the fingerprint inputs of a model gain one entry `lib:<module>` with the
   value `sha256:<hex>` of the file's bytes, for each lib module it imports directly or through
   other lib modules. Changing one lib file changes the fingerprint of its importers only.

- Until: 0.10 (replaced by MG-REQ-0610, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0618_lib_changes_refingerprint_importers`

### MG-REQ-0619 · Testable as plain functions

A Polars step MUST be callable from a normal Python test with a hand-made LazyFrame, without
Mergus running. `mergus preview <model> --step <step>` shows the output of any step:

1. MG-REQ-0619.1: Mergus adds nothing to the model's module, and the step needs no Mergus
   package. Imported from a test and called with LazyFrames built by hand, the step returns
   the same LazyFrame as when Mergus runs it on the same data.

- Until: 0.10 (replaced by MG-REQ-0610, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0619_step_callable_in_pytest`

### MG-REQ-0687 · A `.py` model is Polars only

From phase 0.9 every step of a `.py` model MUST return a Polars LazyFrame. Besides its
steps, the file MAY hold any other Python: imports, constants, classes and private helper
functions:

1. MG-REQ-0687.1: a step whose return is a string literal, adjacent literals included, is
   a validation error with the next free `MG-06xx` code and exit code 1. It names the file,
   the step and the line, and its fix is to write that query as a `.sql` model that this
   model reads.
2. MG-REQ-0687.2: a model file and a `lib` module may import only `polars`, the modules of
   the standard library of the pinned Python (MG-REQ-0681.3) and the project's `lib` modules
   (MG-REQ-0618). Any other import is a validation error with the next free `MG-06xx` code
   and exit code 1 that names the file, the line and the module. A `lib` module is imported
   by its own name (MG-REQ-0618.1), so `import lib.helpers` and a relative import are this
   error too; when `lib` has the module, the fix is the right line, `import helpers`.
3. MG-REQ-0687.3: Mergus never writes or reformats a `.py` model. The step operations of
   MG-REQ-0377 do not apply to it; a client saves its whole text (MG-REQ-0377.7).
4. MG-REQ-0687.4: each of these is a validation error with one `MG-06xx` code and exit
   code 1, naming the step and the line:
   - a return of an f-string, of any binary operation (a LazyFrame has no binary operator that
     returns a LazyFrame), or of a bare variable name;
   - a return of a `.format(...)` call on a string literal;
   - a return of `None`, or a step with no `return`.

- Until: 0.10 (replaced by MG-REQ-0610, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0687_py_model_is_polars_only`
- Phase: 0.9
- Decision: 0128

### MG-REQ-0689 · Python functions applied to rows are named

A model that calls a Polars method which runs a Python function on rows or batches
(`map_elements`, `map_batches`, `map_rows`, `map_groups`, and `apply`) MUST be accepted, and
MUST give a `diagnostic` warning with the next free `MG-06xx` code that names the file, the
line and the method, and says that the call runs in Python row by row, is slow, and cannot
spill. The warning is found on the syntax tree, in the model file and its `lib` modules, from
phase 0.10 its `includes`.

- Kind: behavior
- Verify: test `mg_req_0689_row_functions_warned`
- Phase: 0.9
- Decision: 0128, 0201
