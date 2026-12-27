# The texts of `mergus-plan` (MG-REQ-1318).

plan-unknown-selected = internal error: the selected model `{ $detail }` is not a model of the project
plan-cycle = internal error: the models { $models } read one another in a cycle
plan-gate-not-given = internal error: stage 4 was given no result for the gate `{ $detail }`
plan-existence-not-given = internal error: stage 4 was not told whether `{ $detail }` resolves
plan-gate-mismatch = internal error: an error of the gate `{ $found }` was given under the gate `{ $filed }`
plan-phase-not-later = internal error: the gate `{ $gate }` waits for the phase `{ $phase }`, which is not a phase after { $current }
plan-not-in-stage6 = internal error: the gate `{ $detail }` is checked in stage 4, not in stage 6
plan-no-token = internal error: model `{ $model }` reads `{ $input }`, which has no raw token
plan-execution-fields = internal error: the step of `{ $model }` breaks MG-REQ-0747.4: { $broken }
plan-refresh = { $errors }
plan-bad-option = internal error: the option `{ $option }` of `{ $model }` holds a value it cannot hold
plan-unknown-backfill = internal error: the backfilled model `{ $detail }` is not a selected model
plan-inverted-backfill = internal error: the backfill of `{ $detail }` ends before it starts
plan-incremental-without-period-or-key = model `{ $model }` has `refresh = "incremental"` but neither `partition_by` nor `key`; set `partition_by = "date_trunc('<grain>', <column>)"` to recompute periods, or `key` to merge by key
plan-history-without = history model `{ $model }` does not declare { $missing ->
    [both] `key` and `by`
    [key] `key`
   *[by] `by`
  }; declare the business key and the column or columns that detect a change
plan-backfill-without-partition = model `{ $model }` cannot be backfilled: it has no `partition_by`; give it `partition_by = "date_trunc('<grain>', <column>)"`
plan-backfill-without-rebuild = history model `{ $model }` cannot be backfilled without confirming the rebuild of its history; a backfill rebuilds every version it holds
plan-step-failure = { $name }: { $message }

plan-can-differ = `{ $name }` at line { $line }, column { $column } can return different results on the same data
plan-fix-nondeterministic = make it deterministic, or declare it with `nondeterministic = ["{ $name }"]`
plan-polars-level = a segment that is not Polars has a Polars level
plan-boundaries-not-sorted = its boundaries are not sorted by `from`, then `to`
plan-secret-does-not-resolve = the secret `{ $secret }` does not resolve
plan-fix-write-secret = write a secret reference
plan-part-recursive = a recursive common table expression
plan-part-replace = a `*` with `REPLACE`
plan-part-unnamed = a column without a name, which `AS` gives
plan-part-subquery = a subquery in the select list
plan-part-lambda = a lambda function
plan-part-position = a position such as `#1`
plan-part-table-function = a table function in `FROM`
plan-part-alias = a table alias that names its columns, such as `t(a, b)`
plan-lossy = the column `{ $column }` of type `{ $data_type }` loses information from DuckDB to Polars at the boundary from segment { $from } to segment { $to }
plan-fix-cast = cast `{ $column }` in the step `{ $step }` to a type Polars keeps, for example `VARCHAR` or `DECIMAL(38, <scale>)`
plan-gate-error = { $code }: gate `{ $gate }`{ $about ->
    [step] , model `{ $model }`, step `{ $step }`
    [model] , model `{ $model }`
   *[project] { "" }
  }: { $message }; fix: { $fix }
plan-gate-passes = passes
plan-gate-blocks = blocks: { $count ->
    [one] 1 error
   *[other] { $count } errors
  }
plan-gate-waits = not_applicable until phase { $phase }
plan-gate-in-stage6 = checked in stage 6
plan-blocked = stage 4 blocked: { $count ->
    [one] 1 error
   *[other] { $count } errors
  } in { $gates ->
    [one] 1 gate
   *[other] { $gates } gates
  }
    { $errors }
plan-gate-result = { $gate }: { $result }
plan-numbered = { $model }, step { $step }: { $name } is stored as { $stored }, because { $first } exists
plan-part-columns = `COLUMNS`
plan-part-values = a `VALUES` list
