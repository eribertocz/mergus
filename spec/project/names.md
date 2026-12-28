---
id: project-names
title: The name of a table, and how code reads it
crate: mergus-project
phase: "0.10"
status: draft
depends_on: [project-layout, project-folder-config]
---

# Names

The path of a file is the name of its table. There is nothing else to learn:

| File | Table | In the code |
|---|---|---|
| `sources/shop.toml`, its table `orders` | `raw.shop.orders` | `FROM raw.shop.orders` |
| `models/intermediate/cleaning/customers.sql` | `intermediate.cleaning.customers` | `FROM intermediate.cleaning.customers` |
| `models/gold/sales/monthly.py` | `gold.sales.monthly` | `FROM gold.sales.monthly` |

### MG-REQ-0387 · The path is the name

A model MUST be at `models/<store>/<group>/<table>.sql` or `.py`, and its table MUST be `<store>.<group>.<table>`:

1. MG-REQ-0387.1: exactly two levels under `models/`. A model anywhere else is a validation error with the next free `MG-03xx` code and exit code 1 that
   says where it goes.
2. MG-REQ-0387.2: the group and the table are names of MG-REQ-0305. In raw the group is the connection. `mergus` is no group (MG-REQ-0542.3), nor is a name that DuckDB or DuckLake
   keeps for itself (`main`, `temp`, `pg_catalog`, `information_schema`).
3. MG-REQ-0387.3: a table is unique by its path, and `raw.shop.orders` and `gold.sales.orders` live together. A `.sql` and a `.py` with one path are an error that
   names both.
4. MG-REQ-0387.4: `mergus mv` renames or moves a model with its readers: it shows the lines that change, and changes them with the name or
   nothing. A name that a `.py` model builds while it runs cannot be changed, and is listed.

- Kind: behavior
- Verify: test `mg_req_0387_path_is_the_name`
- Depends: MG-REQ-0305
- Decision: 0200

### MG-REQ-0388 · A table is named whole

SQL, in a `.sql` model or inside a `.py` one, MUST name a table by its three parts, with DuckDB's own syntax and nothing else:

1. MG-REQ-0388.1: `raw.shop.orders`, `intermediate.cleaning.customers`, `gold.sales.monthly`. It is the same when a model is tried and when it is published, and
   whether the table is stored or not. Names are compared without case, as in DuckDB.
2. MG-REQ-0388.2: a name with one or two parts is a `WITH` or a variable of the query, or an error that proposes the whole names that end so.
3. MG-REQ-0388.3: the changes of a loaded table are its name followed by `__changes`: `raw.shop.orders__changes`.
4. MG-REQ-0388.4: the names of before (`raw.<source>__<table>` and a model by its name alone) are read no more (MG-REQ-1546).

- Kind: behavior
- Verify: test `mg_req_0388_tables_named_whole`
- Depends: MG-REQ-0387
- Decision: 0196, 0200

### MG-REQ-0389 · The folder decides the store

The first folder under `models/` MUST decide where the table goes, and no option says it:

1. MG-REQ-0389.1: `models/intermediate/` is the store intermediate and `models/gold/` is gold. No model writes raw. The options `publish`, `catalog`, `schema` and `name` are unknown keys.
2. MG-REQ-0389.2: every model of gold is published, and nothing else is.
3. MG-REQ-0389.3: a model may read tables of the three stores, gold included, that form no cycle (MG-REQ-0375).
4. MG-REQ-0389.4: a model that moves to another path computes its table there. The former table of gold stays, marked as MG-REQ-0547 says.

- Kind: behavior
- Verify: test `mg_req_0389_folder_decides_the_store`
- Depends: MG-REQ-0387
- Decision: 0200

### MG-REQ-0390 · A loaded table takes another name

`mergus mv raw.<connection>.<table> raw.<connection>.<table>` MUST rename a loaded table, or its connection, with its rows and its changes:

1. MG-REQ-0390.1: Mergus copies it, checks that the copy has the same rows and values, and drops the former one, all in one
   transaction of the catalog. When anything fails, nothing changed.
2. MG-REQ-0390.2: before, it says how many rows are copied, that earlier versions will no longer be seen by the new name, and which models change, with
   their lines (MG-REQ-0387.4). It begins when the person confirms.
3. MG-REQ-0390.3: the next load goes on from where the last one stopped. Nothing is published by it, and a model that changed only in the name
   of the table is not computed again.

- Kind: behavior
- Verify: test `mg_req_0390_loaded_table_renamed_whole_or_not_at_all`
- Depends: MG-REQ-0388, MG-REQ-0542
- Decision: 0196, 0200
