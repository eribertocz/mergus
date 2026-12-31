# Pauta 1 · Calculating by parts

A level apart from the [core](1-core.md). It helps when recalculating the whole table is too slow. A fast calculation does not need it.

## 1. The rule

**Each part is calculated alone, with its own rows. The table is the sum of its parts.**

A part is a month, a day, a customer. The code runs as if the other parts did not exist.

What matters follows from that: redoing only the parts that changed gives the same table as redoing them all. It does not depend on the author writing the code in a special way.

Note: `parts` **can change the result**, because the code sees fewer rows. A `row_number() over ()` numbers within each part, not across the whole table.

## 2. How it is declared

```yaml
inputs:
  orders: {from: shop.orders, part: date}
  customers: {from: shop.customers, whole: true}
parts: {by: month, every: month, before: 1}
```

| Field | What it says | Default |
| --- | --- | --- |
| `parts.by` | Column or columns of the **result** that separate the parts | Required |
| `parts.every` | `hour`, `day`, `week`, `month`, `quarter` or `year` | Each distinct value is a part |
| `parts.before` | How many previous parts each part also reads | 0 |
| `parts.after` | How many following parts it also reads | 0 |
| `parts.timezone` | IANA zone where each part starts (`T114` if it does not exist) | `UTC` |
| `inputs.*.part` | Column or columns of that **input** that correspond to `by`, in the same order | The same as `by` |
| `inputs.*.whole` | `true`: the input is read whole in each part | No |

Rules:

1. The columns of `by` are in `columns` (`T103`) and are not `json`, lists, `struct` or `map` (`T113`); those of `part` are in the table that is read (`T104`). There are as many in `part` as in `by` (`T105`).
2. At least one input is separated into parts (`T107`).
3. With `every`, `by` is a single `date`, `timestamp` or `timestamptz` column (`T106`).
4. The column of `part` and that of `by` have the same type. With an `every` of a day or more, they can be two different types of those three. With `hour`, neither is `date` (`T106`).
5. `before`, `after` and `timezone` are written only with `every`. With `hour`, `timezone` is not written: hours are counted in UTC.
6. `part` and `whole` are written only with `parts`, and never together.

## 3. Which part a row belongs to

**Without `every`:** rows with the same values in those columns belong to the same part.

**With `every`:** the part is the unit of time that contains the value.

- Edges are half-open: the start belongs to the part and the end to the next one.
- A week starts on Monday, and a quarter on the first day of January, April, July or October.
- A `timestamptz` is moved to `timezone` before separating it. A `date` and a `timestamp` are used as they are.
- An **hour** is the exception: in a `timestamptz` it is counted in UTC. When a clock change repeats an hour, those are two parts.

A row of an input whose `part` column is empty does not belong to any part. The run stops (`T208`).

## 4. Which parts exist

A part exists if it reads **at least one row** of some input with `part`, counting those that `before` and `after` bring. Inputs with `whole` do not count.

Example: with `before: 1` and sales only in January, January and February exist, because February reads January.

A part that does not exist has no rows in the table, even if the code would return some with empty inputs.

## 5. What each part gives

For each part that exists:

1. Each input with `part` brings the rows of that part, of the `before` previous ones and of the `after` following ones. Calendar units are counted, whether they have rows or not.
2. Each input with `whole` brings all its rows.
3. The code runs.
4. Of what it returns, only the rows of **that** part are kept. Those of the neighboring parts it read with `before` and `after` are discarded. Any other is an error (`T208`), and so is a row with any `by` column empty.

During the calculation, the time zone of the session is `timezone`.

Two consequences:

- A total without `group by` returns a row even if it reads none. If that can happen, write `having count(*) > 0`.
- With `before` or `after`, it is not always detected that the code separates time differently, for example in weeks that start on Sunday: those rows can look like they belong to a neighboring part.

The table is the union of what each part gives. `key`, `required` and `checks` are checked on the whole table, and all the parts are published together or none.

The `examples` of a model with `parts` are calculated with these same rules. If no part exists, the table is empty.

## 6. Which parts must be redone

After any series of runs, the table must equal the one that calculating all the parts now would give. That forces redoing:

- the parts that read a new, changed or deleted row. A row that moves from January to March changes **both**;
- all of them, if an input with `whole`, the code, the definition or the type of a column that is read changed.

Each tool decides how to find out what changed. A change log of the engine works. A column with the load date is **not enough**: it does not show deleted rows, or which part a row that changed part came from.

The reference tool keeps a fingerprint of each part of each input and compares them. If a tool cannot know what changed, it redoes them all.

## 7. Advice for tools

While a model is being written, it helps to compare the result by parts with the same code without parts and show whether they differ. It is not an error, because it can be what the author wants, but it often reveals a forgotten `before`. That advice is given apart from the warnings of `checks`.
