# Pauta 1 · Types

| Type | What it stores | How it is written in `examples` |
| --- | --- | --- |
| `boolean` | True or false | `true` |
| `int8`, `int16`, `int32`, `int64` | Signed integer of 8, 16, 32 or 64 bits | `42` |
| `float32`, `float64` | IEEE 754 floating point number | `0.5`, `"NaN"`, `"Infinity"` or `"-Infinity"` |
| `decimal(p,s)` | Exact number with `p` digits, `s` of them decimals. `p` from 1 to 38 and `s` not greater than `p` (`T002`) | `"10.50"`, or `10.5` if `p` is 15 or less |
| `string` | Unicode text of any length | `"hello"` |
| `binary` | Bytes | `"00ff"`, in hexadecimal |
| `date` | Calendar day, without zone | `"2026-01-31"` |
| `time` | Time of day, without zone, with microseconds | `"13:45:00"` |
| `timestamp` | Date and time without zone, with microseconds | `"2026-01-31T13:45:00"` |
| `timestamptz` | An instant, with microseconds | `"2026-01-31T13:45:00Z"` |
| `uuid` | 128-bit identifier | `"6f1c…"` |
| `json` | A JSON value | the value |
| `{list: T}` | List of values of type `T` | `[1, 2]` |
| `{struct: {a: T, b: U}}` | Named fields | `{a: 1, b: x}` |
| `{map: {key: T, value: U}}` | Keys and values | `{a: 1}` |

`null` means empty in every type, also in `json`. A written value that is not of its type is an error (`T113`): `1.7` and `"5"` are not integers, `"10.555"` is not a `decimal(18,2)`, `"13:45"` is not a `time`, and a `timestamptz` without a zone is not valid. `1.0` is an integer. Text is written as text. When the type is a `decimal(p,s)` with `p` greater than 15, a value with decimals goes in quotes, `"10.50"`, because many YAML readers round it (`T113`). An integer is read with all its digits; a tool that cannot do so rejects it (`T113`).

In a `map`, keys always go in quotes, because YAML here only accepts text keys: `{"1": a}` with `int32` keys.

The JSON value `null` that code returns inside a `json` column is a value, not an empty one: it meets `required`. In `examples` and in the conformance cases it is compared as empty.

A `timestamptz` stores the instant, not the zone it was written with. In `struct`, fields are recognized by their name and their order does not count.

## Comparing

The tool compares values this way in `key`, `parts`, `checks`, `examples` and `history`:

- Texts, by their Unicode code points: `Ana` and `ana` are different, and `B` comes before `a`.
- `NaN` equals `NaN` and is greater than any number.
- Two `json`, by their value, ignoring the order of the keys.

What the code compares follows the rules of the engine.

## Widening without loss

A value fits in another type in these cases, and only in these:

- an integer, in one of more bits;
- `float32`, in `float64`;
- `decimal(p1,s1)`, in `decimal(p2,s2)` if `s1 ≤ s2` and `p1 − s1 ≤ p2 − s2`.

Everything else is converted in the code.

## Equivalences

The column of the engine is the type each one is stored with. A dash means that engine does not have it, and the model is rejected (`T205`).

| Type | DuckDB | PostgreSQL |
| --- | --- | --- |
| `boolean` | `BOOLEAN` | `boolean` |
| `int8` | `TINYINT` | — |
| `int16`, `int32`, `int64` | `SMALLINT`, `INTEGER`, `BIGINT` | `smallint`, `integer`, `bigint` |
| `float32`, `float64` | `FLOAT`, `DOUBLE` | `real`, `double precision` |
| `decimal(p,s)` | `DECIMAL(p,s)` | `numeric(p,s)` |
| `string` | `VARCHAR` | `text`, `varchar`, `char` |
| `binary` | `BLOB` | `bytea` |
| `date`, `time` | `DATE`, `TIME` | `date`, `time` |
| `timestamp`, `timestamptz` | `TIMESTAMP`, `TIMESTAMPTZ` | `timestamp`, `timestamptz` |
| `uuid`, `json` | `UUID`, `JSON` | `uuid`, `jsonb` |
| `{list: T}` | `T[]` | `T[]`, only of simple types |
| `{struct: …}`, `{map: …}` | `STRUCT(…)`, `MAP(…)` | — |

In PostgreSQL, the reference tool sets `datestyle` to `ISO, YMD`, `intervalstyle` to `postgres`, `extra_float_digits` to 1 and `standard_conforming_strings` to `on`. In DuckDB it changes nothing but the time zone.

A type of the engine that is not in the table has no equivalent: the code converts it. For example, `sum()` of a 64-bit integer gives `HUGEINT` in DuckDB and `numeric` in PostgreSQL, and you must write `cast(sum(x) as bigint)`. In ClickHouse, `count(*)` gives `UInt64` and you write `toInt64(count(*))`.

A `null` without a type does not work either: `cast(null as date)`.

From an external table, the reference tool also accepts, in DuckDB, `UTINYINT` as `int16`, `USMALLINT` as `int32`, `UINTEGER` as `int64`, `ENUM` as `string`, and `TIMESTAMP_S` and `TIMESTAMP_MS` as `timestamp`; in PostgreSQL, `json` as `json` and an `enum` as `string`.

A tool for another engine publishes its own table.

**Empty values the engine cannot store.** ClickHouse cannot store an empty (`null`) list, `struct` or `map`. The tool does not replace them with `[]` or any other value: it rejects them (`T214`).

**Engines that do not tell a type apart.** In Snowflake every integer is `NUMBER(38,0)`; BigQuery only has `INT64`, and a query does not report the `p` or `s` of a decimal. There the tool says in its table which types it does not tell apart and which one it stores them in, and checks that each value fits in the declared one (`T205`). With `stored: false`, reading a value that does not fit must fail; if the tool cannot achieve that, it is `T214`.

## In Python, with Apache Arrow

| Type | What the function receives | What it can return |
| --- | --- | --- |
| `boolean`, integers, floats, `binary` | The same Arrow type | The same |
| `decimal(p,s)` | `decimal128(p,s)` | The same |
| `string` | `string` | `string`, `large_string` or `string_view` |
| `date`, `time` | `date32`, `time64(us)` | The same |
| `timestamp` | `timestamp(us)` | Without zone, in `s`, `ms` or `us` |
| `timestamptz` | `timestamp(us)` with zone | With zone, in `us` |
| `uuid`, `json` | Text, or the Arrow extension of that name | The same |
| `list`, `struct`, `map` | The Arrow equivalent | The same |

A type that fits in the declared one without loss is also valid. A column of Arrow type `null` is valid for any type: all its rows are empty. Inside a list it is not: its type must be given.
