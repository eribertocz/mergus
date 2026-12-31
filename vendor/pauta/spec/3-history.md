# Pauta 1 · Keeping the history

A level apart from the [core](1-core.md). It keeps every version of each row when the source only keeps the last one.

It is different from everything else: a table with history **cannot be recalculated**, because it contains data the source has already lost.

## 1. How it is declared

```yaml
columns:
  customer_id: int64
  zone: string
  since: timestamptz
  until: timestamptz
history: {by: customer_id, valid_from: since, valid_to: until}
```

| Field | What it says | Default |
| --- | --- | --- |
| `by` | Column or columns that identify what changes | Required |
| `valid_from` | Column with the start of each version | Required |
| `valid_to` | Column with the end. Empty in the current version | Required |
| `deleted` | `close`: what disappears is closed. `keep`: it stays current | `close` |

1. The columns are in `columns` (`T103`). `by` meets the same as `key` (`T113`). `by`, `valid_from` and `valid_to` are different; the last two are `timestamptz`, and `valid_to` is not `required` (`T112`).
2. The code returns the **current state**: every column except `valid_from` and `valid_to` (`T204`).
3. It is not combined with `parts`, `stored: false` or `key`. The key of the table is `by` plus `valid_from`.
4. The `examples` expect what the code returns, without the two date columns.

## 2. What each run does

The run has one instant, the same for all the rows. What the code returns is compared with the current versions:

| Situation | What happens |
| --- | --- |
| `by` has no current version | One is opened: `valid_from` is the instant and `valid_to` is empty |
| Some other column changed | The current one is closed with the instant and another is opened |
| Nothing changed | Nothing |
| `by` is gone and `deleted` is `close` | The current one is closed |
| `by` is gone and `deleted` is `keep` | Nothing |

1. Two empty values are equal.
2. A version holds from `valid_from`, included, to `valid_to`, not included.
3. The columns of `by` cannot be empty (`T206`) or repeat in what the code returns (`T207`).
4. The instant must be later than all those already stored in the table, even if there are no changes (`T215`).
5. `required` and `checks`, including `rows`, `query` and `reference` to the table itself, look only at the **current** versions. A bad value from a year ago does not prevent storing today's.

## 3. Changing a table with history

It is never recalculated. It is adapted, without losing any version:

- A new column is empty in the versions already stored.
- A type can be widened without loss.
- A column is renamed with `renamed_from`. It is ignored if the new name was already in the table, or if the old one is still in `columns`.
- Removing a column or narrowing a type would lose data: the tool must reject it (`T212`).
- So is removing `history`, or making `by`, `valid_from` or `valid_to` another column (`T212`). Renaming them with `renamed_from` is allowed. Whoever really wants to start over deletes the table by hand.

After adapting the table, the run follows the normal rules. A new column with a value counts as a change and opens another version. Rule `T213` of the core does not apply to a table that already keeps history.
