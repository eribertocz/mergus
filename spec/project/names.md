---
id: project-names
title: The name of a table, and how code reads it
crate: mergus-project
phase: "0.10"
status: draft
depends_on: [project-layout, project-folder-config]
---

# Names

A table has two parts: the schema where it is, and its name. It is written once in each model that reads it:

| Declared in | Table | In the code |
|---|---|---|
| `sources/shop.toml`, its table `orders` | `raw.orders` | The local name that `inputs` gives, such as `orders` |
| `models/cleaning/customers.model.yaml`, `name: intermediate.customers` | `intermediate.customers` | `customers` |
| `models/reports/sales_by_month.model.yaml`, `name: gold.sales_by_month` | `gold.sales_by_month` | `sales_by_month` |

### MG-REQ-0387 · The declaration names the table

The `name` of a declaration MUST be the name of its table, `<schema>.<table>`, and the folders of `models/` only order the files:

1. MG-REQ-0387.1: the schema is what Pauta calls the group, all that is before the last dot. A model may be in any folder under `models/`, at any depth, and moving it changes nothing.
2. MG-REQ-0387.2: a loaded table is `raw.<table>`, with the name it has in its connection or the one that the option `name` of that table gives. When two connections have a table of one name, Mergus proposes
   `raw.<connection>_<table>` for the second, and until one of them has another name it is a validation error with the next free `MG-03xx` code that names both.
3. MG-REQ-0387.3: `mergus` is no schema for a model (MG-REQ-0542.3), nor is `raw`, nor a name that DuckDB or DuckLake keeps for itself (`main`, `temp`, `pg_catalog`, `information_schema`).
4. MG-REQ-0387.4: `mergus mv <table> <table>` renames a model, with its files, its section of `mergus.toml` and the `inputs` and checks of who reads it: it shows the lines that change, and changes them all or none. The code of its
   readers does not change, because it has their local name.

- Kind: behavior
- Verify: test `mg_req_0387_declaration_names_the_table`
- Depends: MG-REQ-0600, MG-REQ-0608
- Decision: 0200, 0201

### MG-REQ-0388 · Code reads its inputs by their local names

The code of a model MUST read only the tables of its `inputs`, each by the local name that is there, and Mergus connects them without changing the code:

1. MG-REQ-0388.1: `customers: raw.customers` makes `FROM customers` read that table, in this model alone. The model `intermediate.customers` may read `raw.customers`, and one that reads both gives them two local names. No model reads itself.
2. MG-REQ-0388.2: a name that is neither an input nor a `WITH` of the query is `T203`. The error proposes the tables of the project that have that name, and the line of `inputs` to add.
3. MG-REQ-0388.3: the code sees the declared columns of an input and no other. The changes of a loaded table are a table too, `raw.orders__changes`, with a declaration of its own (MG-REQ-0609.4).
4. MG-REQ-0388.4: it is the same when a model is tried, when it runs and when it is published.

- Kind: behavior
- Verify: test `mg_req_0388_code_reads_inputs_by_local_name`
- Depends: MG-REQ-0387, MG-REQ-0600
- Decision: 0196, 0200, 0201

### MG-REQ-0389 · The schema says what is published

The schema of a model MUST decide whether it is published, and no option says it:

1. MG-REQ-0389.1: `gold` is published, all of it, and nothing else is. `intermediate` holds the steps in between.
2. MG-REQ-0389.2: a model of any other schema is computed and stored as those of `intermediate`, and gives a warning that says that no report sees it.
3. MG-REQ-0389.3: a model may read tables of every schema, `gold` included, that form no cycle (MG-REQ-0375). One of `intermediate` that reads gold gives the warning of MG-REQ-0392.
4. MG-REQ-0389.4: a model whose `name` changes computes its table there. The former table of gold stays, marked as MG-REQ-0547 says.

- Kind: behavior
- Verify: test `mg_req_0389_schema_says_what_is_published`
- Depends: MG-REQ-0387
- Decision: 0200, 0201

### MG-REQ-0390 · A loaded table takes another name

`mergus mv raw.<table> raw.<table>` MUST rename a loaded table with its rows, its changes and its declaration:

1. MG-REQ-0390.1: Mergus copies it, checks that the copy has the same rows and values, and drops the former one, all in one
   transaction of the catalog. When anything fails, nothing changed.
2. MG-REQ-0390.2: before, it says how many rows are copied, that earlier versions will no longer be seen by the new name, and which models change, with
   the lines of their `inputs` (MG-REQ-0387.4). It begins when the person confirms.
3. MG-REQ-0390.3: the next load goes on from where the last one stopped. Nothing is published by it, and a model that changed only in the name
   of the table is not computed again.

- Kind: behavior
- Verify: test `mg_req_0390_loaded_table_renamed_whole_or_not_at_all`
- Depends: MG-REQ-0388, MG-REQ-0542
- Decision: 0196, 0200, 0201

### MG-REQ-0392 · Tables go from raw to gold

`raw` holds data as it came, `intermediate` what cleans, joins and computes, and `gold` the final tables that people read; metrics are of the semantic layer. A model of `intermediate` that reads a table of gold MUST
be a warning, and never an error, because Pauta accepts it (owner, 2026-12-29):

1. MG-REQ-0392.1: it has the next free `MG-06xx` code and names the model, the table of gold and the line of `inputs`. Its hint gives both ways out: move what they share to a model of `intermediate` that both
   read, or make the reader a model of gold. It blocks neither a run nor a publication.
2. MG-REQ-0392.2: gold that reads gold, `intermediate` or raw gives no warning. A circle is still an error (MG-REQ-0375).
3. MG-REQ-0392.3: `README.md` tells who comes from another tool where its layers go: of dbt, sources to `raw`, staging and intermediate to `intermediate`, and marts to `gold`; of Databricks, bronze, silver and
   gold to `raw`, `intermediate` and `gold`.

- Kind: behavior
- Verify: test `mg_req_0392_intermediate_that_reads_gold_warns`
- Depends: MG-REQ-0375, MG-REQ-0600
- Decision: 0201
