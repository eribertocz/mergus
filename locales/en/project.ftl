# The texts of `mergus-project` (MG-REQ-1318).

project-undeclared-environment = the environment `{ $name }` is not declared; the closest declared one is `{ $closest }`
project-invalid-name = { $kind } name `{ $name }` of `{ $path }` is not a lowercase identifier; use `{ $suggestion }`
project-invalid-toml = `{ $path }` line { $line } is not TOML 1.0: { $message }
project-unknown-key = `{ $path }` line { $line }: unknown key `{ $key }`{ terms-did-you-mean }
project-invalid-value = `{ $path }` line { $line }: key `{ $key }`: { $message }{ terms-did-you-mean }
project-invalid-test = `{ $path }` line { $line }: { $message }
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
project-undeclared-seed = seed `{ $path }` is not declared; add `[seeds.{ $name }]` with its column types to `code/project.toml`
project-seed-without-file = `{ $path }` line { $line }: seed `{ $name }` is declared but `code/seeds/{ $name }.csv` is missing
project-unknown-seed-key = `{ $path }` line { $line }: unknown seed key `{ $key }`{ terms-did-you-mean }
project-unknown-seed-type = `{ $path }` line { $line }: key `{ $key }`: `{ $type_name }` is not a DuckDB column type as DESCRIBE writes it, such as `BIGINT` or `VARCHAR`
project-schema = configuration schema `{ $detail }` is invalid
project-layout-invalid = the project has { $count } problem(s)
project-undeclared = `{ $path }`: no declaration names this file. Write `{ $declaration }` with its table, its inputs and its columns, such as:
    { $lines }
project-async-step = `{ $path }` line { $line }: step `{ $step }` is an `async def`; a step is a plain `def`, or rename it `_{ $step }` to make it a private helper
project-sql-step = `{ $path }` line { $line }: step `{ $step }` returns SQL, and a `.py` model is Polars only; write that query as a `.sql` model, and read that model here
project-foreign-import = `{ $path }` line { $line } column { $column }: module `{ $module }` cannot be imported; { $fix }
project-invalid-return = `{ $path }` line { $line }: step `{ $step }` { $problem }
project-unresolved-parameter = `{ $path }` line { $line } column { $column }: parameter `{ $parameter }` of step `{ $step }` is neither a name of `inputs` nor a function of this file{ terms-did-you-mean }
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
project-trigger-load = `load` is `"all"`, or a list with at least one connection or loaded table
project-trigger-load-unknown = `{ $name }` is not a connection nor a table that one loads{ terms-did-you-mean }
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
project-import-instead = a module of `lib/` is imported by name: write `import { $module }`
project-import-only = import only `polars`, the standard library of Python and the modules of `lib/`, by name
project-returns-none = `None`
project-trigger-source = source `{ $name }` { $why }, so it cannot be a trigger; use a `cron` trigger or another source
project-ports-tree = the SQL parser returned a tree that is not JSON: { $error }
project-run-date = The date of the run's start time in UTC
project-run-time = The run's start time in UTC
project-period-start = Start of the period recomputed, incremental models only
project-period-end = End of that period, excluded
project-the-identifier = `{ $identifier }`
project-pauta = `{ $path }`: { $detail } (Pauta { $rule })
project-pauta-line = `{ $path }` line { $line }: { $detail } (Pauta { $rule })
project-pauta-column = `{ $path }` line { $line } column { $column }: { $detail } (Pauta { $rule })
project-pauta-not-utf8 = the file is not UTF-8
project-pauta-anchor = anchors and aliases are not accepted; write the value again
project-pauta-tag = tags such as `!!str` are not accepted; put a text in quotes
project-pauta-documents = the file has a second document; a declaration is one file
project-pauta-key-not-text = a key is not a text; put it in quotes
project-pauta-key-repeated = the key `{ $key }` is written twice
project-pauta-too-deep = the values are nested too deep
project-pauta-unknown-field = there is no field `{ $field }`{ terms-did-you-mean }
project-pauta-missing-field = the field `{ $field }` is missing
project-pauta-missing-field-of = `{ $of }` has no `{ $field }`, which it needs
project-pauta-wrong-value = `{ $field }` cannot be `{ $value }`
project-pauta-not-together = `{ $field }` cannot be here with the other fields of the declaration
project-pauta-document = the declaration is not valid: { $error }
project-pauta-value = `{ $field }` is not valid: { $error }
project-pauta-decimal = a `decimal(p,s)` cannot have more decimals than digits
project-pauta-file-name = the table is `{ $name }`, so the file must be called `{ $expected }`
project-pauta-name-taken = `{ $first }` already declares the table `{ $name }`; give this one another name
project-pauta-no-file = there is no file `{ $file }` in the project; its path starts at the folder of the declaration
project-pauta-file-not-utf8 = the file `{ $file }` is not UTF-8
project-pauta-schema-case = the schema `{ $schema }` differs only in capitals from `{ $first }`; write both alike
project-pauta-same-name = `{ $field }` has `{ $name }` and `{ $first }`, which are one name; capitals tell no name apart
project-pauta-no-table = the input `{ $input }` reads `{ $table }`, which no declaration of the project names{ terms-did-you-mean }
project-pauta-loop = the table depends on itself, directly or through other tables
project-pauta-no-column = `{ $field }` names `{ $column }`, which is not in `columns`{ terms-did-you-mean }
project-pauta-no-extension = `requires` names `{ $extension }`, which is not in `extensions`
project-pauta-personal = `{ $column }` is a personal column of `{ $table }`: write `personal_data: true`, or `personal_data: false` if it is not one here
project-pauta-no-part = no input is separated into parts; leave at least one without `whole: true`
project-pauta-timezone = there is no time zone `{ $zone }`
project-pauta-every = `every` needs one column in `parts.by`, of type `date`, `timestamp` or `timestamptz`
project-pauta-part-count = the input `{ $input }` is separated by { $its } columns, and `parts.by` has { $by }
project-pauta-part-column = the input `{ $input }` is separated by `{ $column }`, which is not in `{ $table }`; name the column of that table in `part`, or write `whole: true`
project-pauta-part-type = the input `{ $input }` is separated by `{ $column }`, a `{ $its }`, and the table by `{ $by }`, a `{ $own }`: they are not the same parts
project-pauta-history-columns = `by`, `valid_from` and `valid_to` must be different columns
project-pauta-history-type = `{ $column }` of `history` must be `timestamptz`
project-pauta-history-required = `{ $column }` cannot be `required`: it is empty in the current version of a row
project-pauta-identifies = `{ $column }` is a `{ $kind }`, a type that cannot identify rows or parts
project-pauta-reference = the `reference` check does not find `{ $table }` with as many of those columns
project-pauta-reference-type = the `reference` check compares `{ $column }`, a `{ $own }`, with `{ $other }`, a `{ $its }`
project-pauta-check-type = the check `{ $check }` does not work for the type `{ $kind }`
project-pauta-not-of-type = `{ $value }` is not a `{ $kind }`, the type of `{ $column }`
project-pauta-example-input = the example fills `{ $input }`, which is not an input
project-pauta-example-column = the example uses the column `{ $column }`, which does not exist{ terms-did-you-mean }
project-pauta-python-twice = two Python files have the name `{ $name }`
project-pauta-script-in-include = `{ $file }` has a `script` block, which goes in the main file
project-pauta-hides-python = `{ $file }` would hide the module `{ $name }` of Python; give it another name
project-pauta-script = the `script` block of `{ $file }` cannot be read: { $why }
project-pauta-script-open = it is not closed with a line `# ///`
project-pauta-script-twice = there is more than one
project-pauta-script-python = `requires-python` is not a list of versions such as `">=3.12"`
project-pauta-script-list = `dependencies` is not a list of texts
project-pauta-script-package = `{ $package }` is not a package such as `"polars>=1.0"`
project-pauta-not-one-query = the code must be one query
project-pauta-no-query = the file has no query
project-pauta-changes = `{ $construct }` is not a query. Only Mergus creates and changes tables: write the `SELECT` that gives the rows. Data from outside come in by a connection of `sources/`
project-pauta-not-sql = DuckDB cannot read the query: { $error }
project-pauta-pivot = Mergus cannot read what this `PIVOT` reads: write its values, such as `ON month IN (1, 2, 3)`
project-pauta-unknown-construct = Mergus does not know what `{ $construct }` reads
project-pauta-undeclared = the query reads `{ $name }`, which is not in `inputs`{ terms-did-you-mean }
project-pauta-undeclared-table = the query reads `{ $name }`, which is not in `inputs`: add there { $lines }, and read it by the name on the left
project-pauta-check-reads = the query of a check reads `{ $name }`: it reads only the table of its model, as `result`
project-pauta-whole-name = the query reads `{ $name }`: write `{ $local }`, its name in `inputs`
project-pauta-reads-catalog = the query reads the list of tables of the database, which is not in `inputs`
project-pauta-function = `{ $name }` is not a function that a model can use: only those of DuckDB that read nothing outside of `inputs`. Files and addresses come in by a connection of `sources/`
project-pauta-session-value = `{ $name }` is a value of the session, which is not in `inputs`
project-pauta-parameter = the query has the parameter `${ $name }`, and there are none: write the value, or read it from a model of one row
project-pauta-column-twice = the code gives the column `{ $column }` twice; capitals tell no name apart
project-pauta-column-extra = the code gives the column `{ $column }`, which is not in `columns`{ terms-did-you-mean }
project-pauta-column-missing = the code does not give the column `{ $column }`, which is in `columns`
project-pauta-column-type = the code gives `{ $column }` as `{ $given }`, and `columns` says `{ $declared }`: write `CAST({ $name } AS { $duckdb })`
project-former-key = `{ $path }` line { $line }: `{ $key }` is not an option any more: { $instead }
project-former-field = the declaration of the model says it, in `{ $field }`
project-former-none = nothing says it, because the declaration of the model does not need it; remove it
project-former-parameters = there are no parameters; write the value in the model, or in a model of one row that the others read
project-former = `{ $path }`: Mergus does not read this file: { $accepted }
project-former-macros = a model uses only the functions of DuckDB; what several models share is a model that they read
project-wrong-schema = `{ $path }` line { $line }: `{ $name }` cannot be a model, because Mergus or DuckDB keeps the schema `{ $schema }`; use `intermediate`, `gold` or another
project-external-schema = `{ $path }` line { $line }: `{ $name }` is external, and an external table is one that a connection loads: `raw.<table>`
project-repeated-table = `{ $path }` line { $line }: the connections `{ $first }` (`{ $first_path }`) and `{ $second }` both load a table named `{ $name }`; write `name = "{ $proposed }"` in `[tables.{ $table }]`
project-pauta-not-loaded = no connection loads `{ $table }`{ terms-did-you-mean }
project-pauta-refused = DuckDB cannot prepare the query: { $error }
project-pauta-extension = Mergus does not know the extension `{ $extension }` of `requires`
project-pauta-no-engine = `code` has no file for an engine that Mergus uses: write `duckdb` or `python`
project-pauta-not-yet = this version of Mergus reads `{ $field }` and does not run it
project-pauta-external-missing = the table `{ $table }` has no column `{ $column }`{ terms-did-you-mean }
project-pauta-external-twice = the table `{ $table }` has two columns `{ $column }`; capitals tell no name apart
project-pauta-external-type = the table `{ $table }` has `{ $column }` as `{ $given }`, whose values do not fit in `{ $declared }`
project-unpublished = `{ $path }` line { $line }: no report sees `{ $name }`, because only the schema `gold` is published
project-gold-not-stored = `{ $path }` line { $line }: the report of `{ $name }` changes as soon as raw does, without a publication, because it has `stored: false`
project-reads-gold = `{ $path }` line { $line }: `{ $name }` reads `{ $table }`, and tables go from raw to gold
project-gold-python-not-stored = `{ $name }` is in Python and has `stored: false`: no report could read it, because only Mergus computes it
project-gold-not-in-store = `{ $name }` has `stored: false` and reads what the store does not hold: no report could read it, because only Mergus computes it
project-lineage-none = `{ $path }` line { $line }: `{ $name }` uses no table of raw: its lineage is not guaranteed
project-lineage-python = `{ $path }` line { $line }: `{ $name }` passes through Python: Mergus knows the tables it was given, and not what else it read
project-lineage-made = `{ $path }` line { $line }: `{ $name }` has rows that come from no table: Mergus knows the tables it reads, and not where these come from
project-breaks = the change breaks who reads `{ $name }`: { $changes }
project-breaks-readers = the change breaks who reads `{ $name }`: { $changes }. What changes is read by { $readers }
project-breaks-removed = it loses the column `{ $column }`
project-breaks-type = `{ $column }` was `{ $was }` and is `{ $now }`
project-breaks-required = `{ $column }` is not `required` any more
project-breaks-key = its `key` was { $was } and is { $now }
project-breaks-no-key = none
project-breaks-not-own = the store has a table or a view `{ $name }` that Mergus did not make, and the run would replace it
project-pauta-external-none = nothing was loaded into `{ $table }` yet
project-pauta-no-declaration = the input `{ $input }` reads `{ $table }`, which has no declaration{ terms-did-you-mean }: the first load of a table that a model reads writes it, `mergus load`, and `mergus declare { $table }` writes that of one already loaded
