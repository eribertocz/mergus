# 0196 · Tables are named as in SQL

- Status: accepted
- Date: 2026-12-27
- Amends: 0171, 0187
- Rules: MG-REQ-0303, MG-REQ-0304, MG-REQ-0373, MG-REQ-0387, MG-REQ-0388, MG-REQ-0389, MG-REQ-0390, MG-REQ-0531, MG-REQ-0103, MG-REQ-0647, MG-REQ-1350, MG-REQ-1467, MG-REQ-1468, MG-REQ-1485, MG-REQ-1486

## Context
A folder meant three things: a group, a step of the flow and what is published. A model was named alone and a loaded table by its connection, so names had to be
unique and nobody saw where a table was. The owner reviewed it on 2026-12-27, after a study of SQLMesh, dbt, Dataform and Power Query.

## Decision
A table is `catalog.schema.table`, as DuckDB reads it after `USE intermediate`, with no rule of Mergus's own. The catalogs are `raw`,
`intermediate` and `gold`; the schema is `main` unless the person wants another. The catalog of a model is an option, `intermediate` at
first. Folders only group. "Publish" takes the whole project and computes what changed;
the page of a model can publish it alone, with what it needs. Stored intermediates get a catalog of their own, because
the files of a dropped table stay until the versions of its whole catalog expire, and raw keeps those for 30 days.

## Alternatives
- One list of unique names with no catalog in sight: two sources with `orders` do not fit, and what goes to reports needs another mark.
- Layers as schemas of one catalog, as SQLMesh: raw and gold would share keys and retention.
- No current catalog, every name whole: longer, and SQL already has `USE`.

## Consequences
The names of a project of 0.10 are corrected by hand (decision 0198). Moving a loaded table copies it, because DuckLake moves none (tried with DuckDB 2.0.1).
