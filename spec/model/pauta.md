---
id: model-pauta
title: Models written in Pauta
crate: mergus-project
phase: "0.10"
status: draft
depends_on: [project-names, model-sql]
---

# Models are written in Pauta

[Pauta](https://github.com/eribertocz/pauta-spec) is an open standard that says which table a model gives: where it comes from, with what calculation, which columns it
delivers and what they must satisfy. It says nothing of when or how it runs: that is of Mergus. A model takes two files:

```yaml
# code/models/gold/sales_by_month.model.yaml
pauta: 1
name: gold.sales_by_month
inputs:
  orders: raw.orders                      # local name: table
  customers: intermediate.customers
code: {duckdb: sales_by_month.sql}
columns:
  month: date
  total: {type: "decimal(18,2)", required: true}
key: [month]
examples:
  - name: adds up by month
    given:
      orders: [{date: "2026-01-05", customer_id: 1, amount: 10}, {date: "2026-01-20", customer_id: 1, amount: 30}]
      customers: [{id: 1}]
    expect: [{month: "2026-01-01", total: 40}]
```

```sql
-- code/models/gold/sales_by_month.sql
SELECT date_trunc('month', o.date)::DATE AS month, sum(o.amount)::DECIMAL(18,2) AS total
FROM orders o JOIN customers c ON c.id = o.customer_id
GROUP BY ALL
```

| What is written | Where |
|---|---|
| Which table comes out: inputs, columns, `key`, `stored`, `parts`, `history`, `checks`, `examples` | The `.model.yaml` of the model, by Pauta |
| When and how it runs: `fresh`, `every`, `wall_time`, the layout of its files | `mergus.toml` (MG-REQ-0391) |
| How data enters: connections, blocked and replaced values | `sources/` |

### MG-REQ-0600 · A model is what Pauta says

Every model MUST be written in Pauta and mean what Pauta says of it: its files, fields, defaults, types, errors and order of execution, with no variant and no extension of Mergus:

1. MG-REQ-0600.1: a release follows one exact version of Pauta, a commit whose documents, schema and conformance cases are vendored in `vendor/pauta/`. `mergus --version --json`
   and the documentation name it. Another version enters by a specification change, never by itself.
2. MG-REQ-0600.2: a model is its `<table>.model.yaml` and the code files that it names. A `.sql` or `.py` file under `models/` that no declaration names is an error that
   shows the declaration that it lacks and the command that drafts it (MG-REQ-0609).
3. MG-REQ-0600.3: no other form is read: table options in `mergus.toml`, a model that is only its code, whole names inside the SQL, a `.py` file that is not a function, steps, run
   and project parameters, `functions/`, macros of the project. Each is an error with the file, the line and the form accepted, and nothing is converted (MG-REQ-1546.1).
4. MG-REQ-0600.4: an error of Pauta is a typed error of Mergus (MG-REQ-0008) that carries its rule, such as `T203`, in the message and in the member `rule` of the diagnostic. Four
   codes, each the next free `MG-06xx`, serve them: one for `T0`, one for `T1`, one for `T206`, `T207`, `T209` and `T210`, with exit code 2, and one for the rest of `T2`; the others have exit code 1.
5. MG-REQ-0600.5: `extensions` of other tools are kept and ignored, and one in `requires` is `T211`. Mergus defines none.
6. MG-REQ-0600.6: the whole of the models is validated before one runs, without running any code of the project (MG-REQ-0628.7). What an error stops is in MG-REQ-0756.

- Kind: behavior
- Verify: test `mg_req_0600_model_is_what_pauta_says`
- Depends: MG-REQ-0387, MG-REQ-1546
- Decision: 0201

### MG-REQ-0607 · The cases of Pauta pass in every change

Mergus MUST meet the levels `core`, `python`, `parts` and `history` of Pauta on DuckDB, and prove it with every conformance case that applies to them:

1. MG-REQ-0607.1: the CI job `pauta` runs the vendored cases through the same code that a project uses, on every pull request, and a case that fails blocks it. The tests of Mergus stay: they do not
   depend on who wrote the cases.
2. MG-REQ-0607.2: no case is skipped. While the vendored version asks for a model to be published although another of the run fails, which MG-REQ-0906 does not do, those cases are run against what
   MG-REQ-0906 gives, each named in the test with its issue of `eribertocz/pauta-spec`. The list only gets shorter.
3. MG-REQ-0607.3: the documentation says the version, the levels, the engine, the types and limits, the extensions accepted and the settings that Mergus fixes, as Pauta asks.

- Kind: behavior
- Verify: test `mg_req_0607_pauta_conformance_cases_pass`
- Verify: check `pauta`
- Depends: MG-REQ-0600
- Decision: 0201

### MG-REQ-0608 · Tables and columns take names of any language

The names of tables, columns and inputs MUST be those that Pauta accepts, such as `Año` or `señal`, compared in Unicode NFC and in lower case, and quoted by the quoting function of the
dialect (MG-REQ-0007). MG-REQ-0305 stays for what is not a table of a model: connections, environments, triggers.

- Kind: behavior
- Verify: test `mg_req_0608_names_of_any_language`
- Depends: MG-REQ-0305, MG-REQ-0600
- Decision: 0201

### MG-REQ-0609 · Mergus writes the first draft of a declaration

Nobody MUST have to write a declaration from nothing. `mergus declare <table|file> [--dry-run] [--json]`, and the editor, propose it from what is known, and the person keeps, changes or refuses it:

1. MG-REQ-0609.1: for a model, `inputs` from the tables that its code names, with the table of the project that has that name, and `columns` with the types that DuckDB gives when it prepares the
   query. When two tables have the name, such as `raw.customers` and `intermediate.customers`, it asks which; without a terminal it is an error that lists them.
2. MG-REQ-0609.2: a model of `intermediate`, in SQL or in Python, is drafted with `stored: false` written. A model of gold is drafted without `stored`, which is `true`.
3. MG-REQ-0609.3: the columns of a Python model are known when it ran: the draft runs it only when the person asks, after saying so, and publishes nothing.
4. MG-REQ-0609.4: a loaded table that a model reads has its declaration too, with `external: true`, in `sources/<table>.model.yaml`. Mergus writes it with the first load: its
   columns and types, its key and which columns are personal (MG-REQ-1038.1). The columns of MG-REQ-0512 are only in that of its
   `__changes`.
5. MG-REQ-0609.5: a declaration that exists is never changed by itself. The command shows the lines that it would change, such as a new column of the source, and changes them when the person confirms. It keeps
   comments, order and the extensions of others.
6. MG-REQ-0609.6: it never guesses in silence: what it does not know is left out and said.
7. MG-REQ-0609.7: raw keeps the name of a column as its source gives it (MG-REQ-0455). When Pauta does not take it, such as `Order Date`, the declaration and the code have it with `_` in place of each character that is not
   accepted, `Order_Date`, cut to 63, with a number when it is taken, and its `description` begins with the name in raw. Mergus makes the change when it connects the input.

- Kind: behavior
- Verify: test `mg_req_0609_declaration_drafted_and_never_changed_alone`
- Depends: MG-REQ-0600, MG-REQ-0604
- Decision: 0201

### MG-REQ-0610 · A Python model is one function

A Python model MUST be the function that its declaration names, `model` when it names none, which takes one argument for each input and returns one table:

```python
# code/models/gold/risk.py
import polars as pl

def model(customers, orders):
    orders = pl.DataFrame(orders).group_by("customer_id").len("purchases")
    return pl.DataFrame(customers).join(orders, left_on="id", right_on="customer_id", how="left")
```

1. MG-REQ-0610.1: each argument is an object with the Arrow stream interface and nothing more, with the declared columns and types of the input, that can be read as many times as the code wants. The
   result is any object with that interface, a relation of DuckDB included, read once and in batches.
2. MG-REQ-0610.2: `includes` names the shared files of the project. Each is part of the code of the model, in its fingerprint and its definition hash.
3. MG-REQ-0610.3: the block of PEP 723 is checked against the Python of the person (MG-REQ-0627) before the model runs. When it is not satisfied the model stops with `T202`, and the error gives
   the command that installs what is missing in that Python. Mergus installs nothing.
4. MG-REQ-0610.4: the rest of the file is free (MG-REQ-0628), and so is what the function does inside. No line of it is read as configuration.

- Kind: behavior
- Verify: test `mg_req_0610_python_model_is_one_function`
- Depends: MG-REQ-0600, MG-REQ-0627, MG-REQ-0628, MG-REQ-0679
- Decision: 0201

### MG-REQ-0640 · Stored, or computed when it is read

`stored` MUST say whether the table of a model is kept, with the meaning and the default of Pauta:

1. MG-REQ-0640.1: with `stored: true` its rows are in the store, those of the last run that was published (MG-REQ-0906).
2. MG-REQ-0640.2: with `stored: false` a SQL model is a view of the store, that any program reads. A Python model is computed inside the run that needs it, or when Mergus shows it, and then dropped: other
   programs do not see it, and `mergus declare` and the page of the model say so.
3. MG-REQ-0640.3: a model of gold with `stored: false` is the warning of the next free `MG-06xx` code: its report changes as soon as raw does, without a publication. In Python it is an error, `T214`,
   because no report could read it.
4. MG-REQ-0640.4: within a run a model that is not stored and that several read is computed once.

- Kind: behavior
- Verify: test `mg_req_0640_stored_or_computed_when_read`
- Depends: MG-REQ-0531, MG-REQ-0600
- Decision: 0201

### MG-REQ-0650 · Only the parts that changed are computed

A model with `parts` MUST be computed as Pauta says, each part alone with its rows, and only the parts that a change reaches:

1. MG-REQ-0650.1: the parts to compute are those that read a row added, changed or deleted since the result in force was computed, counting `before` and `after`. A row that moved counts for the part
   it left and for the one it entered. For a loaded table they come from its changes (MG-REQ-0518), and for a model from comparing its parts.
2. MG-REQ-0650.2: all of them are computed when the code, the declaration, an input with `whole` or the type of a column that is read changed, and whenever Mergus cannot tell which changed. `plan` says
   how many are computed and why.
3. MG-REQ-0650.3: the table is the same, row by row, as if every part had been computed now. A test compares both after each kind of change, with parts of every unit, over a change of the clock too.
4. MG-REQ-0650.4: `mergus backfill` (MG-REQ-0657) computes the parts of a range again, changed or not.

- Kind: behavior
- Verify: test `mg_req_0650_only_changed_parts_computed`
- Depends: MG-REQ-0518, MG-REQ-0600
- Decision: 0201

### MG-REQ-0659 · History is that of Pauta

A model with `history` MUST keep every version as Pauta says: the code gives the current state, and Mergus opens and closes versions at the instant of the run. No run, flag or change of its code computes the table
again or loses a version; what would lose one is refused (`T212`). Its versions go with it when the model is renamed (MG-REQ-0387.4) or its definition changes (MG-REQ-1201), in the same transaction, and
maintenance never removes it, of whatever schema. Who wants to start over deletes the table (MG-REQ-0546).

- Kind: behavior
- Verify: test `mg_req_0659_history_never_lost`
- Depends: MG-REQ-0546, MG-REQ-0600
- Decision: 0201

### MG-REQ-0660 · Examples are tried without data

The `examples` of a model MUST be tried before it is computed, with its own code and without reading a table of the store:

1. MG-REQ-0660.1: `mergus test [<selection>] [--json]` tries them alone, and says for each one that fails the rows that were expected and did not come, and the rows that came and were not expected.
2. MG-REQ-0660.2: a run tries those of each model that it selects, computed or skipped, whose code, declaration or engine changed since they last passed. One that fails is `T210`: the model is not computed,
   and nothing is published, also when its result is already stored.
3. MG-REQ-0660.3: their rows are written in the project, so a message may show them (MG-REQ-1038.2).

- Kind: behavior
- Verify: test `mg_req_0660_examples_tried_without_data`
- Depends: MG-REQ-0600
- Decision: 0201

### MG-REQ-0668 · A change that breaks who reads a table waits for a person

A run MUST stop with `T213`, before it computes, when a table, stored or not, would change in one of the ways that Pauta calls breaking, or when its name is of a table that this model did not make:

1. MG-REQ-0668.1: the error names each change, the models and the metrics that read what changes, and the command that accepts it: `mergus run --accept <table>`. The same acceptance is a button of the
   publication (MG-REQ-1467).
2. MG-REQ-0668.2: it holds for that change of that table alone, and the audit log says who accepted it and when. A scheduled run accepts nothing.

- Kind: behavior
- Verify: test `mg_req_0668_breaking_change_waits_for_a_person`
- Depends: MG-REQ-0600, MG-REQ-1055
- Decision: 0201

### MG-REQ-0669 · What can give something else is declared

A model that can give another table with the same inputs, because it uses the clock, chance or something from outside, MUST declare `repeatable: false`:

1. MG-REQ-0669.1: it is computed in every run that reaches it, although nothing changed, or as often as `every` says (MG-REQ-0629). When it gives the same rows, what reads it is not computed again.
2. MG-REQ-0669.2: without it, a call that reads the clock or chance with no seed (`now()`, `current_date`, `random()`, `SAMPLE`, `date.today()`, `random` and `numpy.random` of Python and their like), and a path of
   `files/` in the text of a Python model, give a warning with their line, whose fix is that field, and to take out `stored: false`, `parts` and `examples`, which do not go with it. It blocks nothing: Mergus cannot find every case, and the author answers for it.
3. MG-REQ-0669.3: a value that the project sets once, such as a rate or a date, is a model of one row (`key: []`) that the others read.

- Kind: behavior
- Verify: test `mg_req_0669_unrepeatable_model_declared_and_computed`
- Depends: MG-REQ-0600, MG-REQ-0711
- Decision: 0201
