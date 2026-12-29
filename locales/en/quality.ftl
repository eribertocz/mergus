# The texts of `mergus-quality` (MG-REQ-1318).

quality-malformed = malformed check `{ $entry }`: { $reason }; expected `{ $expected }`
quality-non-deterministic = check `{ $entry }` uses `{ $function }`, which is not deterministic: use a run parameter such as `$run_date`
quality-outside-row = check `{ $entry }` reads outside its row through { $construct }: an expression reads only the columns of the row it tests
quality-missing-reference = no relation was given for the model `{ $model }` of a relationship
quality-invalid = { $value } invalid checks

quality-not-sql = the condition does not parse as SQL
quality-not-one-expression = the condition does not parse as one SQL expression
quality-parameter-refused = the condition uses the parameter `{ $shown }`: only `$run_date` and `$run_time` are allowed
quality-manifest-stays = nothing was published: manifest `{ $manifest }` stays visible
quality-nothing-before = nothing was published: no version was published before
quality-the-function = the function `{ $name }`
quality-a-table-function = a table function
quality-a-table-reference = a table reference ({ $kind })
quality-not-model-column = the target is not `<model>.<column>`
quality-not-a-model = `{ $model }` is not a model name
quality-no-model = model `{ $model }` does not exist
quality-wildcard = a wildcard outside `not_null`: `{ $name }`
quality-not-a-column = `{ $name }` is not a column
quality-value-not-literal = a value is not a literal
quality-not-a-percentage = the largest change is not a number from 0
quality-not-a-duration = the largest age is not a duration such as `6 hours`
quality-not-one-sql = the condition is not one SQL expression
quality-not-one-test = it is not one test
quality-wrong-value = its value is not of the type the test takes, or is empty
quality-failed-table = test `{ $test }` of `{ $model }` failed: the test judges the whole table
quality-failed-no-key = test `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows; the model has no key
quality-failed-keys = test `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows; example keys: { $keys }
quality-failed = test `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows
quality-blocked =
    { $failures }
    { $outcome }
quality-a-subquery = a subquery
