# 0079 · A step never gives two columns with the same name

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`model/engines.md`, MG-REQ-0639; `run/gates.md`)

## Context
Polars tells `Nombre` from `nombre`; DuckDB and DuckLake do not. No rule said what happens
when a step gives two such columns, or the same name twice. DuckDB renames one of them
without saying so when it stores a result, so a gold table could get a column name nobody
wrote. Issue #512. The owner delegated the decision.

## Decision
- It is an error before execution, a new `Column names` gate reported with the other gates
  (MG-REQ-0722). dbt and SQLMesh leave this to the warehouse, which fails late or renames.
- Mergus does not number the name as raw does for files (MG-REQ-0455.3). In raw the user does
  not control the names of the source and a load that goes on is worth more; in a model the
  user writes the names and they are the contract of gold.
- Only names that DuckDB must hold are checked: DuckDB steps, Polars steps a DuckDB step
  reads, and model results. A Polars step read only by Polars steps may hold both names,
  since rejecting valid Polars code there would protect nothing.

## Consequences
- `mergus-plan` gets the gate; the caller already gives it every step's columns
  (MG-REQ-0634.1). Issue to follow.
- A database source whose table has two columns equal but for letter case is not covered
  here; it is raised apart.
