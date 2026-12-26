# 0189 · A SQL model is the text of the person

- Status: accepted
- Date: 2026-12-26
- Amends: 0106, 0128, 0187
- Rules: MG-REQ-0374, MG-REQ-0602, MG-REQ-0628, MG-REQ-0630, MG-REQ-0631, MG-REQ-0635, MG-REQ-0637, MG-REQ-0671, MG-REQ-0672,
  MG-REQ-0676, MG-REQ-0679, MG-REQ-0693, MG-REQ-0711, MG-REQ-1122, MG-REQ-1450, MG-REQ-1460, MG-REQ-1502, MG-REQ-1545,
  MG-REQ-1550

## Context
0187 freed Python. On 2026-12-26 the owner asked the same of SQL: what runs is what the person wrote. Three forms of the time when a
model was a list of steps edited one by one were still there: names `_step1` that Mergus gave and reserved, a refusal
of `WITH RECURSIVE` at the top, and a refusal of an expression named as a model.

## Decision
All three go, and with them the list of steps inside Mergus: a model of either language is one code that runs whole. The parts of
a query are read only when somebody asks to see the rows of one. The query runs inside what
stores its result, because a result has to be stored somewhere, and nothing of that is inside the query.

The owner then asked for a review of the whole specification for what no longer holds. It took out the version of Polars from the fingerprint and
from the pins of a release, the levels of Polars, and the word step from the screens.

The owner also found it absurd that a `LIMIT` without an order stops a publication: native SQL is allowed, and only what does not transform
data is refused, such as creating tables or installing extensions. The detector of what may change between runs now only says so.
Tried on 2026-12-26 with DuckDB 2.0.1: of twenty ways to transform, the reader of queries refused only `PIVOT` without a list of values
(`json_serialize_sql` takes `SELECT` alone), and it reads the same `PIVOT` with `IN` and an enumerated type.

`files/` is only a place of exit: a model reads there what models wrote, such as a trained model, and never a file that a person
put. An Excel read from there would go around raw, its history, the protection of personal data and Flow.

## Alternatives
- Keep the names for the editor of steps: that editor went with 0171.
- Accept several statements in a model: a model would no longer be one table, and what it reads could not be known before it runs.

## Consequences
SQL that works in DuckDB on the tables of the project works in Mergus. The files of 0.10 are valid as they are.
