---
id: quality-tests
title: Data tests, actions and output contracts
crate: mergus-quality
phase: "0.5"
status: draft
depends_on: [project-folder-config]
---

# Tests

Tests are written in `checks` of the folder `mergus.toml`. Quality is part of the contract:
a published table promises its columns and types and the rules its data meets.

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
| `quarantine` | After the MVP |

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

- Kind: behavior
- Verify: test `mg_req_0801_check_syntax`
- Depends: MG-REQ-0193, MG-REQ-0305, MG-REQ-0359, MG-REQ-0366, MG-REQ-0367

### MG-REQ-0802 · Locked output contract

A model with `output = "locked"` MUST produce exactly the columns, types and nullability of
`contracts/<model>.json`; a difference blocks in stage 4 with the column-by-column diff.

- Kind: behavior
- Verify: test `mg_req_0802_locked_output_enforced`
- Phase: 0.12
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

- Kind: behavior
- Verify: test `mg_req_0803_block_default_warn_publishes`
- Depends: MG-REQ-0253, MG-REQ-0901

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

- Kind: behavior
- Verify: test `mg_req_0804_tests_reject_clock_functions`
- Depends: MG-REQ-0193, MG-REQ-0801

### MG-REQ-0805 · Strict integrity

With `strict_integrity = true` in `project.toml`, a failed Menura integrity check MUST also
block publication. By default it does not.

1. MG-REQ-0805.1: a check blocks only when it is `failed`, meaning it returned rows
   (MG-REQ-0234). A check omitted for an error or a timeout (MG-REQ-0235) never blocks. The
   block stops the publication after step 3, so the pointer does not move and nothing is
   published (MG-REQ-0902). The error is the next free `MG-08xx` code, exit code 2, not
   retryable, naming each failed check, its relation and the number of rows it returned.

- Kind: behavior
- Verify: test `mg_req_0805_strict_integrity_blocks`
