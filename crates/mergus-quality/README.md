# mergus-quality

Tests, contracts, monitors, gate decisions: the checks of a table and the decision of a run on
them.

## What it does

- Reads the checks of a model with `read_checks` (MG-REQ-0808): those of its declaration, which are
  its `key`, its `required` columns and its `checks`, each as Pauta says, and the `row_count_change`
  and the `freshness` of `[<model>.warnings]`, which only warn.
- Checks those of the whole project when it is validated, and gives the sorted texts of each
  model's checks its fingerprint takes (`model_tests`). An item of `warnings` that is not valid is
  `MG-0802`, with its file, its line, what is wrong and the form of its key.
- Compiles all the checks of a table into one query that returns one row with one `BIGINT` count of
  violations per check, `check_<n>`, then `checked_rows` (MG-REQ-0812). It reads the table once, and
  once more for each check that is a `query` of a person. Every value is bound.
- Decides step 1 of stage 6 on the result of every check (MG-REQ-0803): one that fails blocks the
  whole run with the rule of Pauta that it breaks, `MG-0660`; one that only warns is counted in the
  tally of its table. The message of a blocked run names each failing check by its text in the
  declaration, its model, its failing and total rows, up to three example keys and the manifest that
  stays visible (MG-REQ-0816).
- Compiles the query of the example keys (`compile_examples`) and that of a sample of the failing
  rows (`compile_sample`), and the one that measures each column (`compile_profile`).
- Finds the tables a warning reaches (`propagate`): the warned tables and every table downstream of
  one through lineage of any layer, never upstream (MG-REQ-0819.1).

## What it does not

- It does not run a query: its caller runs it, with the values of `QualityQuery::bind`, the run's
  start time read once per run and the published row count of the manifest.
- It does not prepare the SQL of a `query`, which is held as that of a model (MG-REQ-0606):
  `mergus-cycle` does, when the project is read.
- It does not store results nor samples.
