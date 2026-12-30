# Conformance cases

A tool meets a level if it passes all its cases. The cases are data: they can be used from any language.

The two files are YAML with the same limits as a model. `common` is the files every project of the group has, and `cases` is the list of cases.

## `validate.yaml`

The project is `common` plus `files`, where a file with `null` is removed. `errors` is every error that must come out, by file and rule, without counting repeats or looking at the order.

## `execute.yaml`

Each case starts with an empty database and the project `common` plus `files`. Then the steps are followed, in order:

| Field | What to do |
| --- | --- |
| `files` | Change those files of the project |
| `data` | Replace **all** the rows of those external tables, creating them if they do not exist. What is not named stays the same. A column that is not written is empty |
| `at` | The instant of the run. It only matters with `history` |
| `accept` | Accept the changes that break whoever reads the table |

The whole project runs once, and this is checked:

| Field | What must hold |
| --- | --- |
| `errors` | They are exactly these tables, with these rules. If it is not there, there must be no errors. The projects of these cases are always well written |
| `warnings` | If it is there, they are exactly the tables with warnings from `checks` |
| `hidden` | If it is there, none of these texts is in any message of the tool |
| `tables` | Those tables have exactly these rows, compared as in `examples`. A column that is not written in any row is not compared |

The code of the `core`, `parts` and `history` cases is written for `duckdb` and `postgres`. A case with `engines` only applies to those engines. For another engine it must be translated without changing the results. If the engine cannot store a type, an empty value or a name of the case, the right answer is to reject it with `T205` or `T214`.
