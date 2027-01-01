# mergus-quality architecture

## Main types

| Type | Role |
|---|---|
| `read_checks`, `CheckEntry` | The checks of a model, each with its text on one line |
| `model_tests` | Checks those of the whole project and gives the texts of each fingerprint |
| `Check`, `Action`, `Test` | What a check does, `Block` or `Warn`, and what it asks |
| `compile`, `CompileError` | Turns the checks of one table into one `QualityQuery` |
| `Relation` | The candidate table, its columns and the relations its `reference` checks look at |
| `QualityQuery`, `Parameter` | The SQL, its parameters in placeholder order, its result columns |
| `compile_examples` | The query of up to three keys of the rows that fail one check of rows |
| `compile_sample`, `compile_profile` | The queries of a sample of the failing rows, and of what each column holds |
| `TestResult`, `Outcome`, `Examples` | One check's rows and example keys; passed, warned or failed |
| `Gate`, `Tally` | Whether the run is blocked and its message, each model's counts |
| `Tried` | How an example of a model ended, with the rows that are missing or too many |
| `propagate` | The models a warning reaches downstream through lineage |

## Data flow

1. `read_checks` takes the declaration, whose checks `mergus-project` has read and checked, and the
   option `warnings`, the union of every folder level.
2. `compile` writes one `SELECT` over one scan of the candidate table. The scan adds, for the `key`,
   a `lag`/`lead` window that marks the rows whose key another row has. A windowed `count(*)` would
   be rewritten by DuckDB into a second scan.
3. Each check of rows is `count(*) FILTER (WHERE <violation>)`. A `reference` joins the distinct
   values of the table it names, so no row is repeated. A `query` is a count of its own text, where
   `result` is the candidate.
4. `row_count_change` compares the row count with the bound published count, and `freshness` the
   newest value, a `DATE` read as midnight UTC, with the bound start of the run minus the duration.
5. The caller binds `QualityQuery::bind` and runs the query; the result is one row.
6. For each check of rows that failed, the caller runs `compile_examples`: the same scan, joins and
   violation, grouped by the key columns, ordered by them, limited to three.
7. The caller gives every `TestResult` to a `Gate`. `Gate::message` is the text of a blocked run.
8. After the commit, the caller gives `propagate` the direct upstream models of each model and the
   gold models whose own checks warned; it repeats one pass over the models, adding each one an
   upstream model of which is already reached, until a pass adds none.

## Dependencies

- `mergus-ports`, without the feature `real`: `SqlText`, `SqlValue` and `type_sql`.
- `mergus-contracts`: `Interval`, the one reader of durations, and the texts.
- `mergus-project`: `Declaration`, `ModelOptions` and `ProjectError`.
- Dev-dependencies on `mergus-ports` with the feature `real` and on `arrow`, to run the compiled
  query on a real in-memory DuckDB, and on `mergus-sim`, whose files hold the declarations.
