# 0075 · Raw keeps the column names of files

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`extract/files.md`, MG-REQ-0455)

## Context
MG-REQ-0455 gave every column of a file a normalized raw name (`Nombre Cliente` became
`nombre_cliente`) and matched the columns of different files by that name. Mergus thus chose
the official name of a column, and joined different names without anyone deciding. The owner
ruled that raw keeps names exactly as the file gives them, and that the user decides the
names of gold: Mergus renames nothing unless it can be sure, and it cannot be sure of a name.

## Decision
- A raw column carries its name in the file, every character kept. No rule of MG-REQ-0305
  applies to column names, and database sources already keep their column names.
- Columns of different files are one column only when their names are exactly equal, or when
  `rename` joins them. `rename` is the user's only tool to rename or join in raw; models
  choose the names of gold.
- Names that cannot live side by side in one DuckDB table (equal but for letter case), a
  name repeated in one file, and a name Mergus uses for its own columns do not stop the load:
  the later one gets a numbered raw name (`nombre_1`), the smallest free one, in a fixed
  order, held for later loads and reported. The owner preferred a load that goes on with a
  clear report to one that stops; nothing is joined or dropped, and `rename` can name it
  better. An empty name is read as `column<p>` first, as DuckDB does.
- A `[pii]` key `"<table>.<column>"` splits at its first `.`, since table names have none.

## Consequences
- Phase 0.6 is not released, so no project has raw columns named by the old rule.
- `mergus-source` drops its normalization and numbers taken names; issue to follow.
