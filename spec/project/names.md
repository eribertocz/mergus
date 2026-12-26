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
| A table of a connection | `FROM shop.orders` |
| A model, of any layer | `FROM "facturación USA"`, `FROM customers` |

### MG-REQ-0387 · A name is kept as it is written

Models, layers and connections MUST take the name a person writes, with its capitals, spaces and accents, and show it so
everywhere:

1. MG-REQ-0387.1: only the spaces around it are removed. It has 1 to 63 characters, and none of `"`, `/`, `\` or a control
   character.
2. MG-REQ-0387.2: from it Mergus makes the identifier of MG-REQ-0305, which names the file or the folder and, for other programs, the published
   table: small letters without accents, `ñ` as `ni`, and `_` for anything else. "facturación USA" gives
   `facturacion_usa`. The page of the model shows it as the name for other programs. Nobody writes it in a model.
3. MG-REQ-0387.3: the written name is the key `name` of the section of the model, or of the new section `[layer]` for a folder, in
   `mergus.toml`, and a key of the source file for a connection. It is absent when it is the identifier, so
   a project of 0.10 changes in nothing.
4. MG-REQ-0387.4: the name of a model is unique in the project, whatever its layer (MG-REQ-0303), because the layer is never
   written in the code. Two names with the same identifier are refused, and so is a model named as a connection.
5. MG-REQ-0387.5: Mergus rewrites the code of a person only when that person renames a model: it shows the readers and
   the lines that change, and changes them with the name, or nothing. The table for other programs keeps its name
   unless the person asks for it too, after a warning.
6. MG-REQ-0387.6: a new project has the layers Raw, Intermediate and Gold. A new model goes to one that exists or to a new
   one.

- Kind: behavior
- Verify: test `mg_req_0387_names_kept_as_written`
- Depends: MG-REQ-0303, MG-REQ-0305, MG-REQ-0331
- Decision: 0187

### MG-REQ-0388 · How code names a table

SQL, in a `.sql` model or inside a `.py` one, MUST name a table with DuckDB's own syntax and nothing else:

1. MG-REQ-0388.1: a raw table is `<connection>.<table>`: the connection is its schema, so `shop.orders` and `web.orders` live
   together. A model and a seed are named alone, whether they are stored, published or neither.
2. MG-REQ-0388.2: a name that is no plain identifier goes between double quotes, as DuckDB asks. It is compared without
   case, and the identifier of MG-REQ-0387.2 also finds it.
3. MG-REQ-0388.3: without the quotes it needs, the error names the line and the fix, which one click applies in the
   editor. What Mergus writes in the code has them.
4. MG-REQ-0388.4: when two schemas of one database have tables of the same name, "Add data" proposes another name for the
   second, and shows the schema of each.
5. MG-REQ-0388.5: a connection cannot be named `raw`, nor as a schema of DuckDB (`main`, `temp`, `pg_catalog`,
   `information_schema`).
6. MG-REQ-0388.6: `raw.<source>__<table>` (MG-REQ-0373.2) is still read, and Mergus neither writes nor shows it.

- Kind: behavior
- Verify: test `mg_req_0388_tables_named_as_duckdb_does`
- Depends: MG-REQ-0373, MG-REQ-0387
- Decision: 0187
