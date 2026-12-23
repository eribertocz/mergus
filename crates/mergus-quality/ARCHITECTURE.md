# mergus-quality architecture

## Main types

| Type | Role |
|---|---|
| `parse_check` | Parses one `checks` entry into a `Check`, against a `CheckContext` |
| `CheckContext` | The `SqlParser` port and the names of the project's models |
| `read_checks` | Reads every test of a `ModelOptions`, in both forms, each with its `Origin` |
| `model_tests` | Checks the tests of the whole project and gives the texts of each fingerprint |
| `rewrite_checks`, `Rewritten`, `TestTables` | A deprecated list written as the tables that replace it, or the entries they cannot hold |
| `matches_column` | A `not_null` pattern: a DuckDB `GLOB` without case |
| `Check`, `Action`, `Test` | A parsed entry: `Block` or `Warn`, and the test with its arguments |
| `ExprParameter`, `RunParameter` | A `$run_date` or `$run_time` of an `expr`, at its place in the text |
| `TESTS` | The names of the tests of `quality/tests.md` |
| `CheckError` | `UnknownTest` (`MG-0801`), `Malformed` (`MG-0802`), `NonDeterministic` (`MG-0803`), `OutsideRow` (`MG-0806`) |
| `LocatedError`, `ReadError` | A `CheckError` with its file and line; a port failure or the invalid entries |
| `compile`, `CompileError` | Turns the tests of one table into one `QualityQuery` |
| `Relation`, `Scope` | The candidate table, its columns and referenced relations; every row, or the changed periods |
| `QualityQuery`, `Parameter` | The SQL, its parameters in placeholder order, its result columns |
| `compile_examples` | The query of up to three keys of the rows that fail one row-level test |
| `example_columns` | The `key` columns, else those of the first `unique` test |
| `TestResult`, `Outcome`, `Examples` | One test's rows and example keys, no key, or whole table; passed, warned or failed |
| `Gate`, `Tally`, `BLOCKED` | Whether the run is blocked, each model's counts, the blocked message |
| `propagate` | The models a warning reaches downstream through lineage |

## Data flow

1. `read_checks` takes the options `checks` and `warnings`, the union of every folder level.
   An item of a table is the JSON of that test alone, such as `{"not_null": "*_id"}`:
   `syntax/table.rs` gives its arguments to the same builders as the list form. A text is an
   entry of the deprecated list and goes to `parse_check`. `syntax/item.rs` turns any `Check`
   back into its items, whose TOML is the text of a report, of a fingerprint and of a
   rewritten list.
2. `parse_check` splits the entry into tokens, reads an optional `block` or `warn` prefix
   and the test name, and builds the `Test` from its arguments. For `expr`, it asks the
   `SqlParser` port for the tree of `SELECT <text>` and walks it: the tree must be exactly
   one expression with no clause, no `FUNCTION` node (nor a bare `COLUMN_REF`, which is how
   DuckDB writes `current_date`) may name a clock or random function, and every `PARAMETER`
   must be `$run_date` or `$run_time`, whose places in the text are kept. Bare `COLUMN_REF`s
   match only the five names DuckDB binds without parentheses, so a column `uuid` is valid.
   No node may be a `SUBQUERY` expression, a table reference (a node with a table `type`,
   such as `BASE_TABLE` or `TABLE_FUNCTION`, and no `class`), or a `FUNCTION` that reads
   state outside the row (`row.rs`, MG-REQ-0807). The walk keeps the first such construct
   in preorder; a clock function still wins with `MG-0803`.
   A second parse of the text as the query splices it, `NOT coalesce((<text>\n), false)`,
   refuses what the first tree drops, such as an unused `WINDOW`; the newline ends a line
   comment.
3. `compile` writes one `SELECT` over one scan of the candidate table. The scan adds
   `__mergus_changed` (true in `Scope::Full`, the bound half-open ranges of the
   `partition_by` column in `Scope::Changed`) and, per `unique`, a `lag`/`lead` window that
   marks the rows whose key has another row in the whole table. A windowed `count(*)` would
   be rewritten by DuckDB into a second scan.
4. Each row-level test is `count(*) FILTER (WHERE __mergus_changed AND <violation>)`.
   `relationship` joins the distinct values of the relation the caller gives for the model,
   so no row is repeated. In `expr`, each run parameter becomes a bound placeholder.
   `row_count_change` compares the row count with the bound published count `p`, and
   `freshness` the newest value, a `DATE` read as midnight UTC, with the bound `$run_time`
   minus the duration. `checked_rows` counts the changed rows.
5. The runtime binds `QualityQuery::bind` and runs the query; the result is one row.
6. For each row-level test that failed, the runtime runs `compile_examples`: the same scan,
   joins and violation, grouped by the key columns, ordered by them, limited to three.
7. The runtime gives every `TestResult` to a `Gate`. A failed test without prefix or with
   `block` makes `Gate::blocks` true and `Gate::message` the text of `MG-0804`; a failed
   `warn` test only counts in the model's `Tally`.
8. After the commit, the runtime gives `propagate` the direct upstream models of each model
   and the gold models whose own tests warned; it repeats one pass over the models, adding
   each one an upstream model of which is already reached, until a pass adds none.

## Dependencies

- `mergus-ports`, without the feature `real`: `SqlValue`, `SqlParser` and `PortError`.
- `mergus-contracts`: `Interval`, the one reader of durations.
- `mergus-project`: `ModelOptions`, `Origin`, `ProjectError`, `LayoutError`, `closest_name`
  and `is_valid_name`.
- `serde_json`: the values of the effective options and the parser's tree.
- `thiserror`: derives the errors.
- Dev-dependencies on `mergus-ports` with the feature `real` and on `arrow`, to parse with
  DuckDB's real parser and run the compiled query on a real in-memory DuckDB.
