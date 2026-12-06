# 0079 · Column names DuckDB cannot tell apart are numbered

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`model/engines.md`, MG-REQ-0639)

## Context
Polars tells `Nombre` from `nombre`; DuckDB and DuckLake do not. No rule said what happens
when a step gives two such columns, or the same name twice (`SELECT c.*, p.*` over two tables
with `id`). The outcome was whatever the engine did. Issue #512.

## Decision
- The owner ruled that this is a slip of the person writing the model and that it must not
  stop the run: the later column is stored as `<name>_<n>`, as raw does for files
  (MG-REQ-0455.3), and the report says so. A gate that blocks was considered and refused.
- The numbering is fixed by Mergus, not left to the engine, so the name is the same in every
  run and on every engine, and it is always reported.
- Only names that DuckDB must hold are numbered: DuckDB steps, Polars steps a DuckDB step
  reads, and model results. A Polars step read only by Polars steps keeps both names.
- Gold keeps the letter case the model writes; names are not lowercased.

## Consequences
- `mergus-plan` computes the names; the engines apply them. Issue to follow.
- A database source whose table has two columns equal but for letter case is not covered
  here; it is raised apart.
