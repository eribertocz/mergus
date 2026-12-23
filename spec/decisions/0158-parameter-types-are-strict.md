# 0158 · The type of a parameter counts, in the fingerprint and in an annotation

- Status: accepted
- Date: 2026-12-22
- Amends: 0129, 0093
- Context for: MG-REQ-0693, MG-REQ-0695, MG-REQ-0696, MG-REQ-0374, MG-REQ-1201, #806

## Context
A parameter's value alone, as JSON, does not tell a date from its text nor `1` from `1.0`. "Fits"
an annotation was not defined. No `.sql` model could call a table macro of its own project.

## Decision
- The fingerprint holds the type beside the value: a change of type recomputes the readers.
- An annotation fits its own type alone, and `float` an integer. Python's own rule lets a `bool`
  be an `int`, and Polars then computes another result with no error.
- Table macros of the project are allowed, and the body of every macro is held to what a model
  may call: allowing the call alone would open a way to read files.

- Project parameters and macros enter the definition hash. Without them, `staging` with another
  value, or a branch that changes a macro, would read `prod`'s rows and test nothing. Refusing
  only the reuse would not do: both results would have the same physical table.

## Consequences
No released project has parameters, so none of them changes. A model
that calls a macro gets a new physical table once, at its first run after the upgrade.
