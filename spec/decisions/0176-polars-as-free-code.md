# 0176 · A Polars model is free code, and a model is one code

- Status: superseded by 0201
- Date: 2026-12-26
- Amends: 0106, 0128, 0171
- Rules: MG-REQ-0620 to MG-REQ-0625, MG-REQ-1477, MG-REQ-0612, MG-REQ-0614, MG-REQ-0615, MG-REQ-0616,
  MG-REQ-0619, MG-REQ-0687, MG-REQ-0695, MG-REQ-1204

## Context
Decision 0171 gave the editor the whole code of a model, but the file of a Polars model kept the form of
the list of steps: every public function was a step, its parameters named the tables, and the one named like
the file was the result. The owner went through it point by point on 2026-12-26: a person who knows Polars
writes from the top down, and Mergus must not impose or invent a way of writing.

Tried with 0.9.1: a helper called `limpiar` is refused (`MG-0620`) because its parameter is no table, a file
without functions is refused (`MG-0632`), and `.collect()` is refused (`MG-0624`).

## Decision
- The code is free. A table is read by its name, as in SQL, and the last line is the output, as the last
  `SELECT` is.
- The reading order and the scopes of Python tell a table from a variable. A small trial over the syntax tree
  told them apart in seven cases: own variables, a variable named like the model it reads, functions,
  classes, `for` and `lambda`, lists, and comments.
- `.collect()` belongs to who writes. Mergus computes the output when it is not computed yet.
- Comments compute nothing, as in SQL.
- The old form goes with no period of both. Version 1.0 is not out and nobody uses Mergus yet: the owner
  prefers one form to compatibility. MG-REQ-1546 is not followed here, by this decision alone.

## Alternatives
- One function named like the file, written by Mergus: still a form to explain, and what a person pastes from
  elsewhere does not run.
- A call to read a table, such as `table("erp__sales")`: a notation of our own (MG-REQ-0383).
- The last table computed as the output, wherever it is: it guesses, and a line added at the end would change what is
  published without a word.
- Refusing or warning about `.collect()`: it teaches who already knows.

## Consequences
An editor outside Mergus may underline the name of a table, because nothing in the file defines it. A model is
no longer called from a Python test; functions in `lib/` are. Columns that depend on data computed before
the last line are known only when the model runs. Every `.py` model is written again and computed once.
