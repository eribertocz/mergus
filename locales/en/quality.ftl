# The texts of `mergus-quality` (MG-REQ-1318).

quality-malformed = `{ $entry }` is not valid: { $reason }
quality-not-one-test = it is neither `row_count_change` nor `freshness`
quality-not-of-time = `{ $column }` is not a column of dates or times of this table
quality-not-a-duration = the largest age is not a duration such as `6 hours`
quality-missing-reference = no relation was given for the table `{ $table }` that a `reference` looks at
quality-manifest-stays = nothing was published: manifest `{ $manifest }` stays visible
quality-nothing-before = nothing was published: no version was published before
quality-failed-table = check `{ $test }` of `{ $model }` failed: the check judges the whole table
quality-failed-query = check `{ $test }` of `{ $model }` failed: its query returned { $count ->
    [one] { $count } row
   *[other] { $count } rows
    }
quality-failed-no-key = check `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows; the model has no key
quality-failed-keys = check `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows; example keys: { $keys }
quality-failed = check `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows
quality-blocked =
    { $failures }
    { $outcome }
quality-broken = { $rule }: { $failed }
quality-example-rows = { $count ->
    [0] { $rows }
   *[other] { $rows }
      and { $count } more
    }
quality-example-missing = the example `{ $name }` is not met. Rows expected that did not come:{ $missing }
quality-example-extra = the example `{ $name }` is not met. Rows that came and were not expected:{ $extra }
quality-example-both = the example `{ $name }` is not met. Rows expected that did not come:{ $missing }
    Rows that came and were not expected:{ $extra }
