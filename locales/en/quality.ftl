# The texts of `mergus-quality` (MG-REQ-1318).

quality-unknown-test = unknown test `{ $test }` in check `{ $entry }`{ terms-did-you-mean }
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
quality-unknown-argument = unknown argument `{ $name }`
quality-condition-not-quoted = the condition is not a string in single quotes
quality-missing-max = missing argument `max`
quality-missing-argument = missing argument
quality-positional-after-keyword = a positional argument after a keyword argument
quality-repeated-argument = repeated argument `{ $name }`
quality-extra-argument = extra argument
quality-values-not-a-list = the values are not a list `[<literal>, ...]` of one or more literals
quality-not-a-number = `{ $key }` is not a number
quality-missing-bound = missing argument `min` or `max`
quality-min-exceeds-max = `min` exceeds `max`
quality-not-model-column = the second argument is not `<model>.<column>`
quality-not-a-model = `{ $model }` is not a model name
quality-no-model = model `{ $model }` does not exist
quality-wildcard = a wildcard outside `not_null`: `{ $name }`
quality-not-a-column = `{ $name }` is not a column
quality-column-not-bare = a column is not a bare name
quality-not-a-pattern = `{ $word }` is not a column or pattern
quality-pattern-not-bare = a pattern is not a bare name
quality-value-not-literal = a value is not a literal
quality-max-not-a-number = `max` is not a number from 0
quality-max-not-a-duration = `max` is not a duration such as `6 hours`
quality-not-one-sql = the condition is not one SQL expression
quality-bad-character = a character outside every token, or an unterminated string
quality-not-a-prefix = `{ $prefix }` is not a prefix: write `block` or `warn`
quality-no-test-name = no test name
quality-bad-arguments = the arguments are not `(<argument>, ...)`
quality-no-parenthesis = `{ $name }` is not followed by `(`
quality-not-one-test = it is not one test
quality-wrong-value = its value is not of the type the test takes
quality-failed-table = test `{ $test }` of `{ $model }` failed: the test judges the whole table
quality-failed-no-key = test `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows; the model has no key
quality-failed-keys = test `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows; example keys: { $keys }
quality-failed = test `{ $test }` of `{ $model }` failed on { $failing } of { $total } rows
quality-blocked =
    { $failures }
    { $outcome }
quality-a-subquery = a subquery
