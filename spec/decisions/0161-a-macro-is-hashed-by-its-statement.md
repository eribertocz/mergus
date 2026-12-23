# 0161 · A macro is hashed by its statement

- Status: accepted
- Date: 2026-12-23
- Context for: MG-REQ-0644, #806

## Context
The hash of a macro was that of its `macro_definition`, which DuckDB gives without the parameters.
The implementer of #806 saw that a changed default value, `m(a := 1)` to `m(a := 2)`, kept the
fingerprint of its callers, so a run skipped them and left the old result. No catalog table of
DuckDB shows a default value.

## Decision
The hash is that of the `CREATE MACRO` statement in the file, without comments or layout. When that
statement is not found with certainty, the whole file counts: a model is computed once more than
needed, never left stale. A statement such as `SET VARIABLE` in the file is such a case, because a
default can read it. A default can call another macro of the file too, so the calls of a macro are
also read from its statement.

## Alternatives rejected
- The text of the whole file always: a comment, or another macro, would compute models again.
- The body with the names and types of the parameters: a default value would still be missed.

## Consequences
Every macro has a new hash. No project computes again for it: a model could not call a macro before.
