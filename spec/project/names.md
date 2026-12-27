---
id: project-names
title: Names as people write them, and how code reads a table
crate: mergus-project
phase: "0.11"
status: draft
depends_on: [project-layout, project-folder-config]
---

# Names

A person gives a name once and finds the same one everywhere: on the screen, in the code and in the messages.

| What | Its name in the code |
|---|---|
| A table that was loaded | `FROM raw.orders`, `FROM raw.shop.orders` |
| A model that others build on | `FROM customers`, `FROM "facturación USA"` |
| A model that reports read | `FROM gold.sales_by_month`, `FROM gold.finance.sales_by_month` |

Every table is `catalog.schema.table`, and there are three catalogs: `raw`, what was loaded as it came; `intermediate`, the workbench; and
`gold`, what reports read.

### MG-REQ-0387 · A name is kept as it is written

Models, folders, schemas and connections MUST take the name a person writes, with its capitals, spaces and accents, and show it so
everywhere:

1. MG-REQ-0387.1: only the spaces around it are removed. It has 1 to 63 characters, and none of `"`, `/`, `\` or a control
   character.
2. MG-REQ-0387.2: from it Mergus makes the identifier of MG-REQ-0305, which names the file or the folder and, for other programs, the published
   table: small letters without accents, `ñ` as `ni`, and `_` for anything else. "facturación USA" gives
   `facturacion_usa`. The page of the model shows it as the name for other programs. Nobody writes it in a model.
3. MG-REQ-0387.3: the written name is the key `name` of the section of the model, or of the new section `[folder]` for a folder, in
   `mergus.toml`, and a key of the source file for a connection. It is absent when it is the identifier.
4. MG-REQ-0387.4: a name is unique in its catalog and schema, and may repeat in others: `raw.orders` and `gold.orders` live
   together. Two names with the same identifier in one schema are refused.
5. MG-REQ-0387.5: Mergus rewrites the code of a person only when that person renames a table or moves it to another catalog or
   schema: it shows the readers and the lines that change, and changes them with the name, or nothing. A `.py` model that builds a
   name while it runs cannot be changed: it is listed as one to look at, and its error says why (MG-REQ-1486). The table for other programs keeps its name
   unless the person asks for it too, after a warning.
6. MG-REQ-0387.6: a folder under `models/` only groups models, at most two levels deep. Moving a model between folders changes no name, no
   code and no table.

- Kind: behavior
- Verify: test `mg_req_0387_names_kept_as_written`
- Depends: MG-REQ-0303, MG-REQ-0305, MG-REQ-0331
- Decision: 0187, 0196

### MG-REQ-0388 · How code names a table

SQL, in a `.sql` model or inside a `.py` one, MUST name a table with DuckDB's own syntax and nothing else, as DuckDB reads it after
`USE intermediate`:

1. MG-REQ-0388.1: `customers` is `intermediate.main.customers`, `cleaning.customers` is `intermediate.cleaning.customers`, `raw.orders`
   is `raw.main.orders` and `raw.shop.orders` is itself. It is the same when a model is tried and when it is published, and
   whether the table is stored or not.
2. MG-REQ-0388.2: a name that is no plain identifier goes between double quotes, as DuckDB asks. It is compared without
   case, and the identifier of MG-REQ-0387.2 also finds it.
3. MG-REQ-0388.3: without the quotes it needs, the error names the line and the fix, which one click applies in the
   editor. What Mergus writes in the code has them.
4. MG-REQ-0388.4: a name without its catalog is never looked for in `raw` or `gold`. When one of them has it, the error proposes the whole name
   (`raw.orders`), which one click writes.
5. MG-REQ-0388.5: a schema cannot be named `raw`, `intermediate` or `gold`, nor as one of DuckDB (`temp`, `pg_catalog`,
   `information_schema`). `main` is the schema of whoever chooses none.
6. MG-REQ-0388.6: a seed is `raw.<seed>`, and the changes of a loaded table are its name followed by `__changes`.
7. MG-REQ-0388.7: the names of 0.10 are not read any more (MG-REQ-1546): `mergus migrate --project` writes the new ones in the code once.
   `raw.<source>__<table>` (MG-REQ-0373.2) stays the name of a table loaded before, until the person renames it.

- Kind: behavior
- Verify: test `mg_req_0388_tables_named_as_duckdb_does`
- Depends: MG-REQ-0373, MG-REQ-0387
- Decision: 0187, 0196

### MG-REQ-0389 · The catalog of a model is chosen, not deduced

The catalog and the schema of a model MUST be the options `catalog` and `schema` of its section in `mergus.toml`:

1. MG-REQ-0389.1: `catalog` is `"intermediate"`, the default, or `"gold"`. `raw` is refused: only loads write there. `schema` is
   `"main"` unless it is written.
2. MG-REQ-0389.2: a model of `gold` is published as `gold.<schema>.<name>`. No other model is seen by who reads gold.
3. MG-REQ-0389.3: the folder says nothing (MG-REQ-1546). `mergus migrate --project` writes both options for the models of `models/gold/`.
   A model under `models/gold/` without `catalog` is an error that names that command, so that no project of 0.10 stops
   publishing a table in silence.
4. MG-REQ-0389.4: a change of catalog or schema computes the table in its new place and takes it from the old one in the same
   publication. For a table that leaves gold, or moves inside it, Mergus says first that reports outside must change.

- Kind: behavior
- Verify: test `mg_req_0389_catalog_of_a_model_is_chosen`
- Depends: MG-REQ-0304, MG-REQ-0387
- Decision: 0196

### MG-REQ-0390 · A loaded table moves to another schema

A person MUST be able to rename a loaded table or move it to another schema at any time:

1. MG-REQ-0390.1: DuckLake moves no table, so Mergus copies it, with its changes, checks that the copy has the same rows and
   values, and drops the former one, all in one transaction of the catalog. When anything fails, nothing changed.
2. MG-REQ-0390.2: before, it says how many rows are copied, that earlier versions will no longer be seen, and which models
   change, with their lines (MG-REQ-0387.5). It begins when the person confirms.
3. MG-REQ-0390.3: the next load goes on from where the last one stopped, in the new place.
4. MG-REQ-0390.4: nothing is published by it. The models that changed only in the name of the table are not computed again.

- Kind: behavior
- Verify: test `mg_req_0390_loaded_table_moved_whole_or_not_at_all`
- Depends: MG-REQ-0388, MG-REQ-0516
- Decision: 0196
