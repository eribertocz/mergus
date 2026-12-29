# The texts of `mergus-project` (MG-REQ-1318).

project-undeclared-environment = the environment `{ $name }` is not declared; the closest declared one is `{ $closest }`
project-unknown = `--param`: `[parameters]` of `code/project.toml` declares no `{ $name }`{ terms-did-you-mean }
project-invalid = `--param`: the value of `{ $name }`, a `{ $declared }`, { $reason }
project-other-type = `--param`: `{ $name }` is a `{ $declared }`, but the value is a `{ $given }`
project-step-edit-error = `{ $path }`: { $reason }; nothing was written
project-python = the steps of a `.py` model are edited in its text; save it with `save_python_model`
project-sql = a `.sql` model is edited step by step, not saved as a text
project-no-model = the project has no model `{ $detail }`
project-no-step = the model has no step `{ $detail }`
project-after-itself = step `{ $detail }` cannot be placed after itself
project-empty-name = the name of a step cannot be empty
project-last-step = the last step is always `{ $detail }`; rename the model to rename its result
project-columns-last = step `{ $detail }` has a column list, so it cannot be the last step
project-hidden = step `{ $step }` would read another table: a table or an alias inside it hides `{ $name }`; give one of the two another name
project-unreadable = the steps of the file cannot be read: { $detail }
project-duplicate-model = model `{ $name }` is defined twice: `{ $first }` and `{ $second }`
project-two-languages = model `{ $name }` has two files, `{ $first }` and `{ $second }`; keep one of them
project-invalid-name = { $kind } name `{ $name }` of `{ $path }` is not a lowercase identifier; use `{ $suggestion }`
project-invalid-toml = `{ $path }` line { $line } is not TOML 1.0: { $message }
project-unknown-key = `{ $path }` line { $line }: unknown key `{ $key }`{ terms-did-you-mean }
project-invalid-value = `{ $path }` line { $line }: key `{ $key }`: { $message }{ terms-did-you-mean }
project-invalid-test = `{ $path }` line { $line }: { $message }
project-invalid-partition = `{ $path }` line { $line }: key `{ $key }` is not a period; write `date_trunc('<grain>', <column>)`, the grain `day`, `week`, `month`, `quarter` or `year`
project-expression = `{ $path }` line { $line }: key `{ $key }` holds an expression; configuration values are literals
project-literal-secret = `{ $path }` line { $line }: key `{ $key }` holds a literal secret; write a reference `{ "{" } secret = "<name>" { "}" }` instead
project-malformed-reference = `{ $path }` line { $line }: key `{ $key }` is not a secret reference; write exactly `{ "{" } secret = "<name>" { "}" }` or `{ "{" } file = "<path>" { "}" }`
project-invalid-schedule = `{ $path }` line { $line }: key `{ $key }`: { $message }
project-non-finite-float = `{ $path }` line { $line }: key `{ $key }` is NaN or infinite
project-unknown-section = `{ $path }` line { $line }: section `{ $section }` names no model of this folder{ terms-did-you-mean }
project-invalid-ids = `{ $path }` line { $line }: { $keyed ->
    [yes] key `{ $key }`{ " " }
   *[no] { "" }
  }{ $message }
project-duplicate-ids-entry = `{ $path }` line { $line }: identifier `{ $identifier }` is given to both `{ $first }` and `{ $second }`
project-duplicate-identifier = { $first } (`{ $first_path }`) and { $second } (`{ $path }`) have the same identifier `{ $identifier }`
project-unknown-reference = `{ $path }` line { $line } column { $column }: `{ $name }` is not a model, source table or seed of the project{ terms-did-you-mean }
project-forbidden-sql = `{ $path }` line { $line } column { $column }: { $construct } is not allowed; a model is exactly one read-only SELECT
project-model-cycle = models { $models } form a cycle: { $references }
project-unpreparable-sql = `{ $path }`: DuckDB cannot prepare the model: { $message }
project-positional-parameter = `{ $path }` line { $line } column { $column }: parameter `{ $written }` is positional; run parameters are named: `$run_date`, `$period_start` or `$period_end`
project-forbidden-macro-file = `{ $path }`: { $reason }; a macro file holds only CREATE MACRO statements
project-duplicate-macro = macro `{ $name }` is defined twice: `{ $first }` and `{ $path }`
project-macro-shadows-builtin = `{ $path }`: macro `{ $name }` shadows the built-in function `{ $builtin }`
project-undeclared-seed = seed `{ $path }` is not declared; add `[seeds.{ $name }]` with its column types to `code/project.toml`
project-seed-without-file = `{ $path }` line { $line }: seed `{ $name }` is declared but `code/seeds/{ $name }.csv` is missing
project-unknown-seed-key = `{ $path }` line { $line }: unknown seed key `{ $key }`{ terms-did-you-mean }
project-unknown-seed-type = `{ $path }` line { $line }: key `{ $key }`: `{ $type_name }` is not a DuckDB column type as DESCRIBE writes it, such as `BIGINT` or `VARCHAR`
project-schema = configuration schema `{ $detail }` is invalid
project-layout-invalid = the project has { $count } problem(s)
project-parameter-invalid = `{ $path }` line { $line }: key `{ $key }` { $reason }
project-undeclared = `{ $path }` line { $line }: key `{ $key }`: the environment `{ $environment }` gives `{ $name }` the type `{ $given }`, but `[parameters]` declares no `{ $name }`, so it has no type there{ terms-did-you-mean }
project-parameter-other-type = `{ $path }` line { $line }: key `{ $key }`: the environment `{ $environment }` gives a `{ $given }`, but `[parameters]` declares `{ $name }` as `{ $declared }`
project-name-taken = `{ $path }`{ $located ->
    [yes] { " " }line { $line }
   *[no] { "" }
  }: { $object ->
    [model] model
    [raw-table] raw table
    [step] step
    [macro] macro
   *[seed] seed
  } `{ $name }` is named like the { $like ->
    [run] run parameter
   *[project] parameter of `code/project.toml`
  } `{ $name }`; rename one of them
project-parameter-unknown = `{ $path }` line { $line } column { $column }: step `{ $step }` names the parameter `{ $name }`, which { $period ->
    [yes] only an incremental model with `partition_by` has
   *[no] neither a run nor `code/project.toml` gives
  }{ terms-did-you-mean }; it may use { $usable }
project-annotation = `{ $path }` line { $line } column { $column }: argument `{ $argument }` of step `{ $step }` is annotated `{ $annotation }`, but it receives a `{ $received }`
project-async-step = `{ $path }` line { $line }: step `{ $step }` is an `async def`; a step is a plain `def`, or rename it `_{ $step }` to make it a private helper
project-sql-step = `{ $path }` line { $line }: step `{ $step }` returns SQL, and a `.py` model is Polars only; write that query as a `.sql` model, and read that model here
project-foreign-import = `{ $path }` line { $line } column { $column }: module `{ $module }` cannot be imported; { $fix }
project-invalid-return = `{ $path }` line { $line }: step `{ $step }` { $problem }
project-unresolved-parameter = `{ $path }` line { $line } column { $column }: parameter `{ $parameter }` of step `{ $step }` is not a parameter, a step of this file, a model, a raw table or a seed{ terms-did-you-mean }
project-variadic-parameter = `{ $path }` line { $line } column { $column }: parameter `{ $parameter }` of step `{ $step }` takes any number of inputs; name each input as its own parameter
project-positional-only-parameter = `{ $path }` line { $line } column { $column }: parameter `{ $parameter }` of step `{ $step }` is positional-only; Mergus passes every input by keyword, so move it after the `/`
project-step-cycle = `{ $path }` line { $line }: steps { $steps } form a cycle
project-missing-result = `{ $path }` has no function `{ $stem }`; define `def { $stem }(...)` for the model's result
project-python-syntax = `{ $path }`{ $located ->
    [column] { " " }line { $line } column { $column }
    [line] { " " }line { $line }
   *[no] { "" }
  }: not valid Python: { $message }
project-eager-call = `{ $path }` line { $line } column { $column }: `{ $call }` makes the data eager; return the LazyFrame
project-recursive = `{ $path }` line { $line }: the steps of a model cannot be `WITH RECURSIVE`; write the recursive expression inside a step
project-none = `{ $path }` has no step; a model needs at least one step
project-position = `{ $path }` line { $line }: step { $position } is named `{ $name }`, the name of another position; name it `{ $expected }`
project-name = `{ $path }` line { $line }: step name `{ $name }` { $reason }; name it `{ $expected }`
project-repeated = `{ $path }` line { $line }: step name `{ $name }` is used twice in the model; name it `{ $expected }`
project-skips-previous = `{ $path }` line { $line }: step `{ $step }` does not read `{ $expected }`, the step before it
project-not-before = `{ $path }` line { $line }: step `{ $step }` reads `{ $name }`, which is { $itself ->
    [yes] the step itself
   *[no] a later step
  }; it reads { $first ->
    [yes] a model, a raw table or a seed
   *[no] `{ $expected }`, the step before it
  }
project-large-seed = seed `{ $path }` has { $bytes } bytes, more than 10,000,000; load data of this size from a source instead
project-row-function = `{ $path }` line { $line } column { $column }: `.{ $method }()` runs a Python function row by row: it is slow, and its memory cannot spill to disk; use Polars expressions instead

project-integer-too-large = integer out of the 64-bit range
project-cron-fields = `{ $text }` is not five fields separated by one space: minute, hour, day of month, month and day of week, such as `0 6 * * 1-5`
project-cron-field = the { $name ->
    [minute] minute
    [hour] hour
    [day-of-month] day of month
    [month] month
   *[day-of-week] day of week
  } field `{ $part }` { $problem }; write `*`, `*/n`, a number from { $low } to { $high }, `a-b` or `a-b/n`, or a comma list of them
project-cron-step-alone = has a step after `{ $range }`, which is not a range
project-cron-range = has the range `{ $range }`, whose start is above its end
project-cron-step = has the step `{ $text }`, which is not a number from 1
project-cron-number = has `{ $text }`, which is not a number from { $low } to { $high }
project-duration-seconds = `{ $value }` is not a duration; write a positive number and a unit, `second`, `minute`, `hour` or `day`, once or more, such as `"30 minutes"` or `"1 hour 30 minutes"`
project-duration = `{ $value }` is not a duration; write a positive number and a unit, `minute`, `hour` or `day`, once or more, such as `"6 hours"` or `"1 day 12 hours"`
project-window = `{ $value }` is not a window; write two TOML local times, such as `{"{"} start = 22:00:00, end = 06:00:00 {"}"}`
project-deletes = `{ $value }` is not a way to find deletes; write `{"{"} column = "<name>" {"}"}`, `"compare"` or `"none"`
project-tests = `{ $value }` is not a table of tests; write each test as a key of `[<model>.checks]` or `[<model>.warnings]`, such as `not_null = ["id"]`
project-deletes-files = `{ $value }` is not a way to find deletes in files; write `{"{"} column = "<name>" {"}"}` or `"none"`
project-file-not-utf8 = the file is not UTF-8
project-not-toml-value = is not a TOML value; a string has quotes, as in `country='"PE"'`
project-not-parameters = is not a table of parameters; write `<name> = <value>` in it
project-run-parameter-name = is the name of a run parameter; choose another name
project-not-identifier = is not a lowercase identifier; use `{ $valid }`
project-secret-parameter = is a secret; a parameter is a setting that everyone reads, never a secret
project-array-types = is an array of a `{ $first }` and a `{ $other }`; its values have one type
project-array-empty = is an empty array, which gives its values no type
project-integer-out-of-range = is an integer out of the 64-bit range
project-nan = is NaN or infinite
project-array-nested = holds an array inside an array; a parameter is one list at most
project-parameter-table = is a table; a parameter is one value, or an array of values of one type
project-local-time = is a local time, which is no type of a parameter; write a date with it
project-date-out-of-range = is a date out of range
project-fix-secret = run `mergus secret set { $name }`
project-fix-secret-file = write the secret file `{ $path }`
project-not-a-reference = is not a secret reference; write `{"{"} secret = "<name>" {"}"}` or `{"{"} file = "<path>" {"}"}`
project-every = `{ $text }` is not a duration from 1 minute, such as `5 minutes` or `1 hour`
project-trigger-named-twice = another trigger is named `{ $name }`; give each trigger its own name
project-time-zone = `{ $zone }` is not a name of the IANA time zone database; write one such as `UTC` or `America/Lima`
project-trigger-both = a trigger has `cron` or `source`, not both; split it into two triggers
project-trigger-neither = the trigger has neither `cron` nor `source`; add exactly one of them
project-every-without-source = `every` is only for a `source` trigger; remove it
project-trigger-source-unknown = `{ $name }` is not a source declared in `sources/`{ terms-did-you-mean }
project-trigger-rest = is a `rest` source
project-trigger-mode = is read in `connect` or `live` mode
project-trigger-raw = has `raw = false`
project-trigger-incremental = has no table with `incremental`
project-schedule-key-meant = is not a key of the schedule; did you mean `{ $name }`?
project-schedule-key = is not a key of the schedule; remove it
project-not-webhook = is not a table of `webhook` and `signing_key`
project-not-a-secret-reference = is not a secret reference
project-the-model = model `{ $name }`
project-the-source = source `{ $name }`
project-the-table = table `{ $name }` of { $source }
project-the-column = column `{ $name }` of { $table }
project-ids-unknown-table = is an unknown table; the tables are `model` and `source`
project-not-a-table = is not a table
project-not-an-identifier = is not a { $table_name } identifier: a string `{ $prefix }_` and 16 lowercase base32 characters
project-no-return = has no `return`; return a Polars LazyFrame
project-returns-other = returns { $what }; return a Polars LazyFrame
project-returns-both = returns both SQL and a Polars expression; return a Polars LazyFrame from every `return`
project-f-string = an f-string
project-binary-operation = a binary operation
project-bare-variable = a bare variable
project-format-literal = `.format(...)` of a string literal
project-macro-not-utf8 = its text is not UTF-8
project-macro-refused = DuckDB refuses a statement ({ $message })
project-macro-other-objects = it creates objects other than macros, seen in { $functions }
project-in-the-macro = { $construct } in the macro `{ $name }`
project-step-reserved = starts with `_step`, which is reserved for Mergus
project-step-pattern = does not match `^[a-z][a-z0-9_]*$`
project-step-taken = is the name of a model, a raw table or a seed of the project
project-starts-recursive = it starts with `WITH RECURSIVE`
project-has-no-step = it has no step
project-no-list-of-queries = it is not a list of queries
project-text-not-utf8 = text that is not UTF-8
project-table-named = table name `{ $table }`
project-no-statement = no statement
project-statements = { $count } statements
project-no-tree = no tree
project-not-a-select = a statement DuckDB does not parse as a SELECT ({ $message })
project-unreadable-steps = steps that cannot be read
project-table-function = table function `{ $name }`
project-function = function `{ $name }`
project-import-instead = a module of `lib/` is imported by name: write `import { $module }`
project-import-only = import only `polars`, the standard library of Python and the modules of `lib/`, by name
project-reads = `{ $path }` line { $line } reads `{ $name }`
project-returns-none = `None`
project-trigger-source = source `{ $name }` { $why }, so it cannot be a trigger; use a `cron` trigger or another source
project-ports-tree = the SQL parser returned a tree that is not JSON: { $error }
project-ports-not-read = the SQL parser does not read `{ $text }`
project-ports-steps = the steps written for `{ $path }` do not read back as they were given
project-run-date = The date of the run's start time in UTC
project-run-time = The run's start time in UTC
project-period-start = Start of the period recomputed, incremental models only
project-period-end = End of that period, excluded
project-the-identifier = `{ $identifier }`
