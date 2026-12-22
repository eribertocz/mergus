# 0143 · What the step form of a `.sql` model leaves valid, and `mergus fmt` for SQL

- Status: accepted
- Date: 2026-12-22
- Context for: MG-REQ-0676, MG-REQ-0677, MG-REQ-0699, MG-REQ-0377, MG-REQ-0658, #847, #798

## Context
Before any code of #798, #847 showed that the rules of SQL steps contradict what works today.
The first model of `mergus new model` (`SELECT 1 AS id`) would not validate; no rule defined
`mergus fmt` for a `.sql` file; the fate of `raw.<source>__<table>` was not said; and some valid
text had no place in the canonical form.

## Decision
- A first step may read no project relation. The rule against it caught no mistake that matters
  and refused constant and calendar models. Its error code is used for a step operation that
  cannot be done (MG-REQ-0377.8).
- `raw.erp__sales` and `erp__sales` are both valid, with no warning. The first keeps every
  project of 0.8 working; the second is the short form of the steps. They are two different
  texts, so changing one into the other computes the model once more, and nothing does it for
  the user.
- `mergus fmt` exists from 0.9 for `.sql` models alone (MG-REQ-0699); the TOML files join in
  0.12, as planned. It writes nothing when a model has an error, so a project is never left
  half formatted.
- The canonical form keeps everything the user wrote: column lists, `MATERIALIZED`, every
  comment, and the bytes of literals. Before a write, the text is read back and compared.
- A step operation writes any result whose steps can be read again, even with validation errors,
  so that a client can save work in progress; it refuses what would break the file.

## Alternatives rejected
- Refusing files with loose comments or a column list: a file valid for `run` could not be
  edited step by step, with no reason the user would see.
- Deprecating `raw.`: every project would compute its models again, for a shorter name only.
- A selection for `fmt`: the whole project is formatted in one pass, as the TOML files will be.

## Consequences
- The models whose top-level common table expressions do not form a chain are still refused
  from 0.9 (decision 0106).
