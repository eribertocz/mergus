# Pauta 1 · Core

How a transformation model is written, and which table must come out of it.

"Must" marks an obligation. "Can" and "may" mark an option. Codes such as `T203` name the rule that is broken; the list is in [errors.md](errors.md).

## 1. What a model is

A model is a table with a name and declared columns, calculated from other tables.

`table = calculation(inputs)`

A calculation that delivers three tables is three models; what they share can be a fourth. What the standard is for and what it leaves out is in [0-purpose.md](0-purpose.md).

## 2. The files

A **project** is a folder. Each model takes:

- one declaration, `<table>.model.yaml`;
- one or more code files, each in its own language and with nothing added.

The folders inside the project mean nothing.

Rules for the declaration:

1. It is YAML 1.2 in UTF-8, with the types of JSON and nothing else. It must be rejected if it has anchors, tags, repeated keys or keys that are not text (`T001`). `no`, `yes` and `on` are text. A date is text. The order of the keys means nothing.
2. It must satisfy [`model.schema.json`](../schema/model.schema.json). An unknown field is an error, never a warning (`T002`).
3. Code files are in UTF-8 too (`T005`).
4. The file is named after the last part of `name`, with the same capitals and compared in Unicode NFC (`T003`), and no other model has that `name`, ignoring case (`T004`).

A tool must validate the whole project before running anything, and run nothing if there is an error whose code starts with `T0` or `T1`.

## 3. The fields

| Field | Required | What it says |
| --- | --- | --- |
| `pauta` | Yes | Version of the format: `1` |
| `name` | Yes | Name of the table: `group.table` |
| `columns` | Yes | Columns it delivers, with their type |
| `code` | Yes, except with `external` | Files with the calculation |
| `external` | No | `true`: someone outside the project fills the table |
| `inputs` | If it reads anything | Tables it reads |
| `key` | No | Columns that identify a row |
| `stored` | No | `false`: it is not stored, it is calculated when read. Default: `true` |
| `repeatable` | No | `false`: the same inputs can give something else. Default: `true` |
| `checks` | No | Checks on the data |
| `examples` | No | Tests of the calculation |
| `parts` | No | Calculate by parts: [2-parts.md](2-parts.md) |
| `history` | No | Keep every version: [3-history.md](3-history.md) |
| `description`, `owner`, `tags` | No | Documentation. They do not change the table |
| `extensions`, `requires` | No | What belongs to one tool |

### Names

`name` has two or more parts, separated by dots. Each part, and each column or input name, has 1 to 63 characters of any language, without spaces, dots or `/ \ : * ? " < > |`. The tool decides which database and schema a name corresponds to.

Names are compared in Unicode NFC and in lower case. Two columns, two inputs or two groups cannot differ only in that (`T110`). The group is everything before the last dot.

In the code, a name that only has `a-z`, `0-9` and `_` can be written without quotes, unless it is a word of the engine, such as `user` or `order`. The others follow the rules of the engine. A name the engine cannot store as it is, for example because it would cut it, is rejected (`T214`).

### `external`

Describes a table that already exists. It only accepts `pauta`, `name`, `external`, `columns`, `key`, `description`, `owner`, `tags` and `extensions`.

In every run, the tool must check that the table exists (`T217`), that it has the declared columns, ignoring case (`T204`; also if two match), and that their types are the declared ones or fit in them (`T205`). The table can have more columns. If the engine has a type this standard does not know, the tool may accept it only when **all** its possible values fit in the declared one, and it publishes that in its table of types. If the engine does not tell the declared type apart from others, the tool checks each value in every run, as [types.md](types.md) says. Anything else needs a view made outside the project. The error belongs to the external table, and what reads it does not run. Checking `key` and `required` is optional. The tool never modifies the table. If it is a view, the models receive what it gives in UTC.

### `inputs`

On the left, the **local name** the code uses. On the right, the table:

```yaml
inputs:
  orders: shop.orders                  # short form
  customers: {from: shop.customers}    # long form: the same
```

1. Every table that is read must have a declaration in the project (`T101`), either a model or an `external`.
2. The code reads local names, without a group. Reading anything else is an error (`T203`).
3. The tool connects each local name to its table **without modifying the code**. It can put a `WITH` in front, create views or pass arguments.
4. A model cannot read itself, directly or indirectly (`T102`).
5. The code receives **only** the declared columns of each input, with their declared type. The order of the rows is not defined.

A model runs after the tables in its `inputs` and those its `reference` checks look at. The order comes only from there: there is no need to analyze the code. `T102` and `T216` count both. That is why two tables cannot check each other with `reference`, not even with `severity: warn`; a third model does that.

### `code`

On the left, the engine or language. On the right, the path of the file, relative to the declaration, with `/` and inside the project (`T005`):

```yaml
code:
  duckdb: by_month.sql
  postgres: by_month.pg.sql
```

1. Each key states that the file gives the declared table on that engine. The tool uses the code for the engine it runs on and, if there is none, the Python code if it meets that level. If there is none it can run, it rejects the model (`T201`); it never tries code on an engine that is not listed.
2. The key of a SQL engine is its name in lower case: `duckdb`, `postgres`, `snowflake`, `bigquery`, `spark`, `clickhouse`, `trino`, `mysql`, `sqlserver`. The list is open: another engine uses its own name.
3. **SQL.** One single query that reads and changes nothing (`T202`). It can end in `;` and have comments. No templates. Reading a file, an address, the catalog of the engine or a session setting is reading something undeclared (`T203`). Functions must be those of the engine, or of an extension that only calculates. One that runs other SQL or leaves the database, such as `dblink`, is `T203`; so is one created by the user, because it can change without anyone noticing. The tool publishes which extensions it accepts. A `WITH` can have the same name as an input and hides it, following the rules of the engine.
4. **Python.** A file with a function. It is called `model`, or whatever `function` says. It receives one argument per input, with its local name, and returns the table. The arguments and the result are objects with the Apache Arrow stream interface (`__arrow_c_stream__`). Each argument can be read as many times as needed. The tool hands over objects that offer only that, so that code that passes in one tool passes in all.

```yaml
code:
  python: {file: score.py, function: score, includes: [common/dates.py]}
```

Only Python accepts this long form; for the others, the key holds the path directly.

**What it needs installed.** It is written in the file itself, with the `script` block of the Python standard [PEP 723](https://peps.python.org/pep-0723/):

```python
# /// script
# requires-python = ">=3.11"
# dependencies = ["scikit-learn==1.5.2"]
# ///
```

The tool must run the code in an environment that satisfies it, or stop (`T202`). A block that cannot be understood, or that is not closed, is `T115`. If the tool cannot check a package, for example one requested by address, it is `T202`. Without a block, the author does not promise which versions it works with. Pinning an exact version of each package reduces the differences between computers but does not remove them: those packages install others.

**Other files of your own.** `includes` lists `.py` files of the project, with paths relative to the declaration, like `file`. The code imports each one by its name without the folder: `import dates`. No two can have the same name, counting the main file. None in `includes` is named like a module of the Python standard library, such as `json.py` (`T115`). It should not be named like a package either, because it hides it. What those files need is written in the block of the main file; if they have one of their own, it is `T115`. If one changes, the code changed.

**What cannot be detected.** Python can read files, networks and other tables without the tool noticing. The author answers for the result coming only from `inputs`. If it depends on anything else, they say so with `repeatable: false`.

Code that fails when it runs is `T202`, also if a package is missing.

While a model runs, the time zone of the session is UTC. With `parts`, it is that of `parts.timezone`. Checks are always calculated in UTC. If another setting of the engine changes results, such as the first day of the week, the tool fixes it and publishes its value.

### `columns`

```yaml
columns:
  month: date                                            # short form
  total: {type: "decimal(18,2)", required: true}         # long form
```

In YAML, a `decimal(18,2)` inside `{ }` goes in quotes, because it has a comma. On its own line it does not need them.

The long form accepts `type`, `required`, `personal_data`, `description` and `renamed_from`. The types are in [types.md](types.md).

1. The code must return exactly these columns, in any order and ignoring case (`T204`). The table stores them as written here. Inside the YAML files, however, names are always written the same way.
2. Each one must have the declared type, or one that fits in it without loss (`T205`).
3. `required: true` means it is never empty (`T206`). By default it can be.
4. `renamed_from` says what it was called before. It only changes something in a table with [`history`](3-history.md).

5. `personal_data: true` says that its values are about a person who can be identified, with them alone or together with other data: a name, an email, an identity number. The next section says what it obliges to.

### `personal_data`

```yaml
columns:
  customer_id: int64
  email: {type: string, personal_data: true}
```

| Value | What it says |
| --- | --- |
| `true` | The values are about a person who can be identified, directly or together with other data. They need not say who it is: a salary or a diagnosis next to a customer number counts, and so does a code put in place of a name |
| `false` | Somebody looked and says that they are not |
| Not written | Nobody has said. It does not mean that they are not personal |

It is what the author says, not a legal opinion. The mark does not change the table or how it is calculated, and adding or removing it breaks nobody. It says nothing about who can read the column: permissions are outside the standard.

1. **It is not lost in silence.** If an input has a personal column and the model delivers one with the same name, ignoring case, the model must say whether it is personal (`T116`). `personal_data: false` is the way to say that here it is not, for example because it is now a total of many people. The two columns that `history` adds do not count.
2. **It is not shown.** When a model delivers or reads a personal column, also through a table with `stored: false`, no message of the tool can hold a value read from the tables: neither an error, nor a warning, nor a log. The texts of the engine and of the Python code often have them, so they are not passed on. The tool still gives the rule, the model and, when it knows them, the column and how many rows. What is written in the project can be shown.
3. **It is passed on.** If a tool publishes a description of the table, the mark goes in it.

**What cannot be detected.** A personal column that changes its name, or that ends inside another one, does not give `T116`. A tool that can follow the columns through the code may warn about it. Nor can the tool prevent what the Python code itself prints. The author answers for the marks.

### `key`

The columns that identify a row. They do not repeat (`T207`) and are not empty (`T206`), without writing `required`. They must be in `columns` (`T103`), and not be `json`, lists, `struct` or `map` (`T113`).

`key: []` means the table has exactly one row. Without `key`, nothing is promised and there can be repeated rows.

### `stored`

- `true`: whoever reads the table sees the result of the last published run.
- `false`: whoever reads it sees the result with the inputs of that moment. It is usually a view. It does not accept `parts` or `history`.

A table with `stored: false` gives what its code gives in UTC, and that is what every model or check that reads it receives. Someone who reads it from outside the project may see something else if their session is in another time zone: the tool prevents it or warns about it in its documentation. What it promises (`key`, `required`, `checks`) is checked only in each run.

### `repeatable`

A normal model gives the same with the same inputs. If the calculation uses randomness, the current time or something from outside, it must declare `repeatable: false`. Then it does not accept `parts` or `examples`, and it is always stored. It does accept `history`.

The tool cannot discover every case by itself. What is declared is the responsibility of the author.

### `checks`

Checks on the **whole** table, after calculating it and before publishing it. With [`history`](3-history.md), they look only at the current versions.

| `type` | Fields | A row is bad if |
| --- | --- | --- |
| `allowed` | `column`, `values` | The value is not in the list |
| `range` | `column`, `min`, `max` | The value is less than `min` or greater than `max` |
| `reference` | `columns`, `to: {table, columns}` | No row of the other table has those values |
| `rows` | `min`, `max` | The table has fewer or more rows |
| `query` | `name`, `code` | The query returns it |

1. An empty value passes `allowed` and `range`. In `reference`, a row with any of its columns empty passes.
2. `min`, `max` and `values` are values of the type of the column, written as in [types.md](types.md) (`T113`). `allowed` and `range` are not used with `json`, `binary`, lists, `struct` or `map`, and `range` is not used with `boolean` or `uuid` either. `range` and `rows` have `min`, `max` or both.
3. `severity: error`, the default, stops the publication (`T209`). `severity: warn` publishes and warns. If a check stops the publication, the warnings need not be given.
4. The columns must exist (`T103`). `reference` names a table of the project and as many of its columns as in `columns`, and all of them exist (`T111`). The types of each pair are equal, or one fits in the other. It can be the table itself: then it looks at the new rows.
5. The code of `query` is SQL and follows the rules of `code`. Its only input is the calculated table, with the name `result`.

### `examples`

Input rows and the rows that must come out. They are tested with the same code and without touching real data.

```yaml
examples:
  - name: adds up by month
    given:
      orders:
        - {date: "2026-01-05", amount: 10}
        - {date: "2026-01-20", amount: 30}
    expect:
      - {month: "2026-01-01", total: 40}
```

1. An input that is not named has no rows. A column that is not written is empty, in `given` and in `expect`, even if it is `required`.
2. Only inputs and columns that exist are named (`T109`), with values of their type (`T113`).
3. They are compared as sets of rows, counting repeated ones and ignoring the order. Two `float64` are equal if their difference is at most 10⁻⁹ times the larger of the two without sign; two `float32`, 10⁻⁶ times. A subtraction that should give zero may not meet it: it is better to round in the code.
4. `checks`, `key` and `required` do not apply to the examples.
5. An example that is not met prevents publishing the model (`T210`). If the code fails when calculating it, it is `T202`; if a row, of an input or of the result, does not belong to its part, `T208`.

When a model has code for two engines, the examples are the way to check that both promise the same.

### `extensions` and `requires`

```yaml
extensions:
  org.duckdb: {order_by: [month]}
```

Each extension goes under a reversed domain that its author controls. Ignoring it cannot change the table. If it does change it, it must appear in `requires`, and a tool that does not understand it rejects the model (`T211`). What `requires` names is in `extensions` (`T108`). Whoever rewrites a file keeps the extensions they do not understand.

## 4. Running a model

1. The tool checks that the code reads only what is declared and returns the declared columns. In SQL this can be known without running it.
2. The `examples` are tested.
3. The table is calculated with the inputs as they are at that moment.
4. The columns, `required`, `key` and `checks` are checked.
5. It is published **all or nothing**. If something fails, whoever reads the table sees the previous one, unchanged. Publishing a table does not delete or change any other; if the engine does not allow that, it is `T214`. The exception is a table of the project with `stored: false` that can no longer exist after an accepted change: it is rebuilt in the same run, and if its code no longer works, it stops existing until it is fixed. With `stored: false`, what is kept is the previous definition, which still shows the data of each moment.

If a model fails, those that read it, directly or indirectly, do not run (`T216`). The others can run.

The result must always be that of the current definition with the current inputs. Each tool decides how to get it. If a tool cannot give that result, it rejects the model and says so (`T214`); it never publishes something else in silence.

## 5. Changing a model

Changing the code, the inputs, the columns or the type of the columns that are read forces a recalculation of the whole table.

Some changes break whoever already reads it:

| Change | Does it break? |
| --- | --- |
| Adding a column | No |
| Widening a type without loss | No |
| Making a column `required` | No |
| Changing `personal_data` | No |
| Removing or renaming a column | Yes |
| Changing a type in any other way | Yes |
| Removing `required` | Yes |
| Changing, adding or removing `key` | Yes |
| Adding `history` | Yes. When accepted, the history starts empty |

On a change that breaks, the tool must stop (`T213`) until a person accepts it. If the table no longer exists, there is nobody to break. Each tool decides how it is accepted. Removing `history` is covered in [its document](3-history.md).

If a table with that name already exists and did not come from this model, the tool also stops (`T213`) until a person accepts replacing it.

Removing a model from the project does not delete its table.

## 6. Conforming to the standard

| Level | What it requires |
| --- | --- |
| `core` | This document, [types.md](types.md) and [errors.md](errors.md) |
| `parts` | `core` and [2-parts.md](2-parts.md) |
| `history` | `core` and [3-history.md](3-history.md) |
| `python` | `core` and Python code |

A tool meets a level if it passes all the cases of that level in [`conformance/`](../conformance/README.md) for the engine it claims. If a case uses a type, an empty value or a name the engine cannot store, the tool passes it by rejecting it with `T205` or `T214` and publishing it among its limits. It must publish its levels, its engines and the types it accepts, and reject with `T214` what belongs to a level it does not meet, except a model that only has Python code, which is `T201`.

One exception: it can run a model with `parts` without meeting that level **only** if it calculates each part separately, as its document says.

## 7. Versions of the standard

While the standard is a [draft](0-purpose.md), what follows does not bind yet.

The number in `pauta` changes only when the meaning of something already written changes, or when a field is added. A tool rejects a number it does not know. A file with `pauta: 1` always means the same.

## 8. Security

The code of a project is executed. A tool must treat someone else's project as someone else's program: prevent the SQL from writing or reading files and networks, and not run Python, or install its packages, unless the person allows it. It should also use a user of the engine with permission only for what is needed. Validating a project never runs its code.
