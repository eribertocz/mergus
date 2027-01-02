# Pauta 1 · Errors

A tool must give the code of the rule together with the file or the table, and a text that explains what to do. The text is free, except that it does not show [personal data](1-core.md#personal_data).

## When reading the project

| Code | Rule |
| --- | --- |
| `T001` | The file is not valid YAML with the types of JSON |
| `T002` | It does not satisfy the schema |
| `T003` | The file is not named after the table |
| `T004` | Another model has the same name |
| `T005` | A code file does not exist inside the project, or is not in UTF-8 |
| `T101` | An input reads a table the project does not declare |
| `T102` | A model depends on itself, directly or indirectly |
| `T103` | `key`, `parts.by`, `history` or `checks` name a column that does not exist |
| `T104` | The `part` column is not in the table that is read |
| `T105` | `part` and `by` do not have the same number of columns |
| `T106` | The types do not allow separating those parts |
| `T107` | No input is separated into parts |
| `T108` | `requires` names an extension that is not there |
| `T109` | An example names an input or a column that does not exist |
| `T110` | Two names differ only in case or in their Unicode form |
| `T111` | `reference` names a table or columns that do not exist, or of types that cannot be compared |
| `T112` | The columns of `history` do not work |
| `T113` | A written value is not of the type of its column, or the type does not work for that check, `key` or `by` |
| `T114` | The time zone does not exist |
| `T115` | The Python `script` block cannot be understood, or one of its files is named like another or like a Python module |
| `T116` | A column named like a personal one of an input does not say whether it is personal |

A file with `T001` to `T005` is not reviewed further and does not count as part of the project. `T001` to `T005` are reviewed in that order, and each file gives only the first. `T004` is given on the second file, in alphabetical order of its path. `T110` between groups is given the same way, on the second file. An earlier file counts if it passed `T001`, `T002` and `T003`, even if it later gives `T005`. `T102` is given on each model of the cycle and on those that depend on it.

## When running

| Code | Rule |
| --- | --- |
| `T201` | There is no code for an engine the tool can use |
| `T202` | The code is not a single query, or fails when it runs |
| `T203` | The code reads something it did not declare |
| `T204` | The columns are not the declared ones |
| `T205` | A type is not the declared one |
| `T206` | A column that cannot be empty is empty |
| `T207` | `key` is not met |
| `T208` | A row, of an input or of the result, does not belong to its part |
| `T209` | A check with `severity: error` found bad rows |
| `T210` | An example does not give what it expects |
| `T211` | `requires` names an extension the tool does not understand |
| `T212` | The change would lose history |
| `T213` | The change breaks whoever reads the table, or replaces one that is not its own, and nobody accepted it |
| `T214` | The tool or the engine cannot give what the model asks for |
| `T215` | The instant of the run is not later than the last version |
| `T216` | It did not run because a table of its `inputs` or of its `reference` checks failed |
| `T217` | An external table does not exist or cannot be read |

If a model breaks several, the first in this order is given, which is the order of the run:

`T216` and `T217` go before all others. Then:

1. What the tool cannot do: `T211`, `T201`, `T214`.
2. The code: `T203`, `T202`, `T204`, `T205`. In Python, what is not known until the run goes after point 4.
3. The examples: `T202`, `T208`, `T210`.
4. The changes: `T213`, `T212`, `T215`.
5. The data: `T208`, `T206`, `T207`, `T209`. Code that fails when it runs with real data is `T202`.
