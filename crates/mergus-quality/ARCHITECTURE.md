# mergus-quality architecture

## Main types

| Type | Role |
|---|---|
| `parse_check` | Parses one `checks` entry into a `Check` |
| `read_checks` | Parses every `checks` entry of a `ModelOptions`, each with its `Origin` |
| `Check`, `Action`, `Test` | A parsed entry: `Block` or `Warn`, and the test with its arguments |
| `TESTS` | The names of the tests of `quality/tests.md` |
| `CheckError` | `UnknownTest` (`MG-0801`), `Malformed` (`MG-0802`), `NonDeterministic` (`MG-0803`) |
| `LocatedError` | A `CheckError` with the file and line of its entry |
| `compile` | Turns the tests of one table into one `QualityQuery` |
| `Relation`, `Scope` | The table and its columns; every row, or the changed periods |
| `QualityQuery`, `Parameter` | The SQL, its parameters in placeholder order, its result columns |

## Data flow

1. `read_checks` takes the `checks` option, the union of every folder level, and parses each
   entry with `parse_check`.
2. `parse_check` splits the entry into tokens, reads an optional `block` or `warn` prefix
   and the test name, refuses a clock or random function among the arguments or inside
   the SQL of `expr`, and builds the `Test` from its arguments.
3. `compile` writes one `SELECT` over one scan of the table. The scan adds the column
   `__mergus_changed` (true for every row in `Scope::Full`, the bound half-open ranges of
   the partition column in `Scope::Changed`) and, per `unique`, a window that marks the rows
   whose key has another row in the whole table.
4. Each row-level test is `count(*) FILTER (WHERE __mergus_changed AND <violation>)`.
   `relationship` joins the distinct values of the whole referenced model, so no row is
   repeated. `row_count_change` and `freshness` read the whole table: the row count against
   the bound previous count, the newest value against `$run_date` minus the duration.
5. The runtime binds `QualityQuery::bind` and runs the query; the result is one row.

## Dependencies

- `mergus-ports`, without the feature `real`: `SqlValue`.
- `mergus-project`: `ModelOptions`, `Origin`, `closest_name` and `is_valid_name`.
- `serde_json`: the values of the effective options.
- `thiserror`: derives `CheckError`.
- Dev-dependencies on `mergus-ports` with the feature `real` and on `arrow`, to run the
  compiled query on a real in-memory DuckDB.
