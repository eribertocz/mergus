---
id: quality-tests
title: Data tests, actions and output contracts
crate: mergus-quality
phase: "0.5"
status: draft
depends_on: [project-folder-config]
---

# Tests

From phase 0.10 the rules that the data of a table meets are in its declaration, by Pauta (MG-REQ-0808). The tests of the table below, in `checks` of the folder `mergus.toml`, are
of 0.9.

| Test | Checks | Dimension |
|---|---|---|
| `not_null(cols)` | No nulls; `*_id` patterns allowed | Completeness |
| `unique(cols)` | No duplicates over the columns | Uniqueness |
| `accepted_values(col, [values])` | Only listed values | Validity |
| `range(col, min=, max=)` | Value between bounds | Validity |
| `relationship(col, model.col)` | Every value exists in another model | Consistency |
| `expr('<sql boolean>')` | Condition true for every row | Validity |
| `row_count_change(max=<pct>)` | Row count vs previous publication | Volume |
| `freshness(col, max=<duration>)` | Newest value is recent | Freshness |

| Prefix | Action |
|---|---|
| none or `block` | The new version is not published (default) |
| `warn` | Published with a visible warning |
| `quarantine` | Phase 0.14 (decision 0192) |

### MG-REQ-0801 · Test syntax

Each `checks` entry MUST parse as `[block|warn] <test>(<arguments>)` with the tests of this
table. An unknown test or a malformed entry MUST be a validation error with the closest test:

1. MG-REQ-0801.1: an entry is an optional prefix `block` or `warn` followed by at least one
   space, the test name, `(`, its arguments separated by `,`, and `)`. Spaces MAY surround
   every token. Positional arguments come first, then keyword arguments `<name>=<value>`.
2. MG-REQ-0801.2: a column is a bare name `[A-Za-z_][A-Za-z0-9_]*`, never quoted, and is
   quoted as an identifier in the query (MG-REQ-0007). In `relationship` the second argument
   is `<model>.<column>`, the model a name of MG-REQ-0305 that the project defines.
3. MG-REQ-0801.3: literals are: a string in single quotes, a quote inside it written `''`; a
   number, an optional `-`, digits, an optional `.` and digits, and an optional exponent
   `e` or `E`, an optional sign and digits; `true` or `false`, without case.
4. MG-REQ-0801.4: the arguments of each test are exactly:
   - `not_null(<pattern>, ...)`: one or more patterns, each a column in which `*` matches any
     run of zero or more characters. A pattern names every output column of the model that
     it matches without case; a pattern that matches no column checks nothing;
   - `unique(<column>, ...)`: one or more columns, without `*`;
   - `accepted_values(<column>, [<literal>, ...])`: a list in square brackets of one or more
     literals;
   - `range(<column>, min=<number>, max=<number>)`: at least one of `min` and `max`; both bounds
     are inclusive, and with both `min` MUST NOT exceed `max`;
   - `relationship(<column>, <model>.<column>)`;
   - `expr(<string>)`: one string whose text, a SQL boolean, the `SqlParser` port parses as
     `SELECT <text>` without error (MG-REQ-0193);
   - `row_count_change(max=<number>[%])`: a number from 0, a percentage with or without `%`;
   - `freshness(<column>, max=<duration>)`: a duration of MG-REQ-0366.5, unquoted.
5. MG-REQ-0801.5: an entry whose name before `(` is not one of the eight tests is an
   unknown test. Its error has the next free `MG-08xx` code and names the closest test
   (MG-REQ-0359) among the eight names.
6. MG-REQ-0801.6: any other entry that does not follow MG-REQ-0801.1 to MG-REQ-0801.4 is
   malformed, including another prefix such as `quarantine`, a missing, extra, repeated or
   unknown argument, a wildcard outside `not_null`, and a model that does not exist. Its
   error has the next free `MG-08xx` code after that of MG-REQ-0801.5 and says what is wrong.
7. MG-REQ-0801.7: both errors are raised when the project is validated, before any stage
   runs, with exit code 1, not retryable, and the origin of the entry (MG-REQ-0367).

- Until: 0.10 (replaced by MG-REQ-0806, decision 0198: the form goes, `MG-0801` included, and an unknown test is an unknown key of the tables)
- Kind: behavior
- Verify: test `mg_req_0801_check_syntax`
- Depends: MG-REQ-0193, MG-REQ-0305, MG-REQ-0359, MG-REQ-0366, MG-REQ-0367

### MG-REQ-0802 · Locked output contract

A model with `output = "locked"` MUST produce exactly the columns, types and nullability of
`contracts/<model>.json`; a difference blocks in stage 4 with the column-by-column diff.

- Until: 0.10 (replaced by MG-REQ-0600, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0802_locked_output_enforced`
- Phase: 0.14
- Depends: MG-REQ-0356
- Decision: 0057

### MG-REQ-0803 · Block by default

A failing test without prefix MUST block the publication of the whole run (exit code 2). A
`warn` test MUST publish and attach the warning to the table.

1. MG-REQ-0803.1: a blocking failure is an error with the next free `MG-08xx` code, exit code
   2, not retryable, returned by step 1 of stage 6 (MG-REQ-0901) before any commit. A command
   ends with it once it runs stage 6.
2. MG-REQ-0803.2: step 1 returns, per tested gold table, its counts of passed, warned and
   failed tests. Stage 6 writes them into the table's `quality` entry of the manifest
   (MG-REQ-0253.3), with status `warned` when a test warned and none failed. Propagation
   through lineage and clearing are MG-REQ-0819.
3. MG-REQ-0803.3: the tests of a model that is not published run on its result as soon as it is
   computed. A blocking failure ends the run with the code of .1 and exit code 2 before a model that
   reads it is computed and before any commit, also in a project that publishes nothing. A result whose
   blocking test failed is never an available result (MG-REQ-0712).
4. MG-REQ-0803.4: a test of such a model that names another model (`relationship`) runs once both are
   computed: the other one goes first, and the models that read the tested one wait for the test.
   When the other model reads the tested one, only that test waits for it, and it still runs before
   any commit. A named model left out of the selection follows MG-REQ-0717.

5. MG-REQ-0803.5: from phase 0.10 it holds for the checks of MG-REQ-0808, with `severity: error` as `block` and `severity: warn` as `warn`.

- Kind: behavior
- Verify: test `mg_req_0803_block_default_warn_publishes`
- Depends: MG-REQ-0253, MG-REQ-0901
- Decision: 0163, 0164, 0201

### MG-REQ-0804 · Tests use run parameters, not clocks

Tests MUST NOT use non-deterministic functions (`current_date`, `now()`); they use run
parameters such as `$run_date`:

1. MG-REQ-0804.1: the text of an `expr` is checked on the `SqlParser` tree of
   `SELECT <text>`, never on the text, so a string literal never matches. A function call
   whose name, without case, is one of `current_date`, `current_time`, `current_timestamp`,
   `localtime`, `localtimestamp`, `now`, `today`, `get_current_time`,
   `get_current_timestamp`, `transaction_timestamp`, `random`, `uuid` and `gen_random_uuid` is
   rejected. `expr('shipped <= current_date')` is rejected; `expr('note <> ''now()''')` is not.
2. MG-REQ-0804.2: the only parameters an `expr` MAY use are `$run_date`, the `DATE` of the
   run's start time in UTC, and `$run_time`, the run's start time as a `TIMESTAMP` in UTC.
   The caller reads that time once per run and passes it; the query binds both. Another
   parameter makes the entry malformed (MG-REQ-0801.6).
3. MG-REQ-0804.3: a rejected function is a validation error with the next free `MG-08xx`
   code after those of MG-REQ-0801, raised when the project is validated, with exit code 1,
   not retryable, the function's name and the origin of the entry (MG-REQ-0367).

- Until: 0.10 (replaced by MG-REQ-0808, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0804_tests_reject_clock_functions`
- Depends: MG-REQ-0193, MG-REQ-0801

### MG-REQ-0805 · Strict integrity

With `strict_integrity = true` in `project.toml`, a failed Menura integrity check MUST also
block publication. By default it does not.

1. MG-REQ-0805.1: a check blocks only when it is `failed`, meaning it returned rows
   (MG-REQ-0234). A check omitted for an error or a timeout (MG-REQ-0235) never blocks. The
   block stops the publication after step 3, so the pointer does not move and nothing is
   published (MG-REQ-0902, from phase 0.10 MG-REQ-0906.1). The error is the next free `MG-08xx` code, exit code 2, not
   retryable, naming each failed check, its relation and the number of rows it returned.

- Kind: behavior
- Verify: test `mg_req_0805_strict_integrity_blocks`
- Decision: 0201

### MG-REQ-0806 · Checks are TOML tables and DuckDB SQL

From phase 0.9, a model's tests MUST be written as two TOML tables of the folder
`mergus.toml`, `[<model>.checks]` and `[<model>.warnings]`, also under `[all]`, with no
notation of Mergus's own (MG-REQ-0383):

```toml
[fact_sales.checks]          # a failure blocks publication
not_null = ["*_id"]
unique = ["sale_id", ["country", "day"]]
accepted_values = { status = ["paid", "cancelled"] }
relationship = { customer_id = "dim_customer.customer_id" }
freshness = { sale_date = "6 hours" }
row_count_change = 20

[fact_sales.warnings]        # a failure publishes with a warning
expect = ["amount >= 0", "sale_date <= $run_date"]
```

1. MG-REQ-0806.1: `checks` holds the tests whose failure blocks (`block`), `warnings` those
   that publish with a warning (`warn`). Both accept the same keys, every key is optional, and
   any other key is a validation error that names the closest key (MG-REQ-0359).
2. MG-REQ-0806.2: `not_null`: a list of columns, each a column name or a DuckDB `GLOB`
   pattern, matched as `SELECT * GLOB '<pattern>'` matches, without case. `unique`: a list
   whose items are a column, checked alone, or a list of columns, checked together.
3. MG-REQ-0806.3: `accepted_values`: a table from a column to a list of TOML strings, numbers
   or booleans. `relationship`: a table from a column to `"<model>.<column>"`, or to a list of
   them, each one test, the model one the project defines. `freshness`: a table from a column to a duration (MG-REQ-0384).
   `row_count_change`: the largest change from the previous publication, in percent, a number
   from 0.
4. MG-REQ-0806.4: `expect`: a list of DuckDB SQL boolean expressions, each true for every row,
   each parsed by the `SqlParser` port as `SELECT <text>` without error (MG-REQ-0193), under
   MG-REQ-0804 and MG-REQ-0807 as an `expr`. It replaces `range` and `expr`. A NULL passes a
   `range` and fails an expression, so `range(amount, min=0, max=10)` is
   `"amount IS NULL OR amount BETWEEN 0 AND 10"`, and with one bound
   `"amount IS NULL OR amount >= 0"`.
5. MG-REQ-0806.5: each item is one test, with the semantics of the test of the same name in
   the table above, at each level of the folder that writes it. It is reported as the TOML
   of the item alone, such as `not_null = "*_id"`, `unique = ["country", "day"]`,
   `freshness.sale_date = "6 hours"` or `expect = "amount >= 0"`. An entry of the list form
   keeps the text and the number of tests it has until it is migrated.
6. MG-REQ-0806.6: `checks` written as a list of strings (MG-REQ-0801) is deprecated: it keeps
   working with a warning, with the next free `MG-08xx` code, that shows the table form, and
   `mergus migrate --project` rewrites it (MG-REQ-1546). Both forms block and publish the same
   data. Two entries of one action on one column that the tables cannot hold, two
   `accepted_values`, `freshness` or `row_count_change`, leave the list of that model as it is:
   `migrate` names them and the warning stays. Phase 0.10 removes the list (MG-REQ-1546.1). `mergus fmt`, `mergus suggest` and the UI write only the table form.
7. MG-REQ-0806.7: the errors of both forms are raised when the project is validated, as
   MG-REQ-0801.7 says: `mergus validate` and every command that reads the project report them
   before any stage runs.
8. MG-REQ-0806.8: the fingerprint of a model takes its tests as a sorted list of one text per
   item, with its action, the same for both forms. A model without tests keeps the fingerprint
   it had before this rule.
9. MG-REQ-0806.9: a test that DuckDB cannot compute, such as an expression that casts a text
   that is not a number, is the error `MG-0808`, with exit code 1, not retryable. It names
   the model and carries DuckDB's message, and nothing is published. It is not a failed test,
   so a `warnings` item stops the publication too. A failure whose kind the port gives
   (MG-REQ-0153) stays as MG-REQ-0905.1 says.

- Until: 0.10 (replaced by MG-REQ-0808, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0806_checks_as_tables`
- Phase: 0.9
- Depends: MG-REQ-0193, MG-REQ-0359, MG-REQ-0383, MG-REQ-0384, MG-REQ-0801, MG-REQ-0804, MG-REQ-1546
- Decision: 0110, 0155, 0156

### MG-REQ-0807 · Check expressions read only the model's row

From phase 0.8, every SQL text a test holds (the string of `expr`, MG-REQ-0801.4, and from
phase 0.9 each item of `expect`, MG-REQ-0806.4) MUST be a validation error, with the next free
`MG-08xx` code, exit code 1, not retryable, and the origin of the entry (MG-REQ-0367), when
its tree (MG-REQ-0193) holds any of:

1. MG-REQ-0807.1: a subquery, a table function or a table reference: an expression reads only
   the columns of the row it tests;
2. MG-REQ-0807.2: a call of `getenv`, `nextval`, `currval`, `setseed`, `current_setting`,
   `getvariable`, or of a clock or random function MG-REQ-0804 forbids.

The error names the rejected construct. It is raised when the project is validated, before any
stage runs.

- Until: 0.10 (replaced by MG-REQ-0808, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0807_check_expression_reads_only_its_row`
- Phase: 0.8
- Depends: MG-REQ-0193, MG-REQ-0367, MG-REQ-0801, MG-REQ-0804
- Decision: 0116

### MG-REQ-0808 · Checks are those of Pauta

The rules that the data of a table meets MUST be those of its declaration, `required`, `key` and `checks`, tried on the whole table before it is published, history models on their current rows:

1. MG-REQ-0808.1: `allowed`, `range`, `reference`, `rows` and `query` mean what Pauta says. They are computed together in as few passes as they allow (MG-REQ-0812), and the SQL of a `query` is held as that of a model (MG-REQ-0606).
2. MG-REQ-0808.2: what a check finds is reported as MG-REQ-0813, MG-REQ-0815, MG-REQ-0816 and MG-REQ-0819 say, by the text of the check in the declaration.
3. MG-REQ-0808.3: Mergus watches two things more, which are of the runs and not of the table: `[<model>.warnings]` of `mergus.toml` takes `row_count_change`, the largest change of the number of rows since the last
   publication, in percent, and `freshness`, a table from a column to a duration. They warn and never block.
4. MG-REQ-0808.4: MG-REQ-0817 goes on without configuration.

- Kind: behavior
- Verify: test `mg_req_0808_checks_of_the_declaration`
- Phase: 0.10
- Depends: MG-REQ-0391, MG-REQ-0600, MG-REQ-0803
- Decision: 0201
