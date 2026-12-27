---
id: ui-table-names
title: Where a table goes, shown in full, and errors as they are
crate: mergus-http
phase: "0.11"
status: draft
depends_on: [project-names, ui-model-studio]
---

# Where a table goes

```
Catalog            Schema      Name
[ raw          ]   [ main ▾ ]  [ orders ]
What you load,     Groups by   What you
as it came         topic       call it
```

### MG-REQ-1485 · Every table is shown as catalog, schema and name

Wherever a table is made or moved, the UI MUST show its three parts in one row, in this order, each with one line of help:

1. MG-REQ-1485.1: when data are added the catalog is `raw` and cannot be changed, the schema is `main` until the person chooses or creates another,
   and the name is proposed (MG-REQ-1451.3). The tables of one database keep their names and take one schema for all.
2. MG-REQ-1485.2: for a new model the catalog is `intermediate`, or `gold` when the person chooses it. Nothing else is needed but a name.
   Both can be changed later (MG-REQ-0389.4).
3. MG-REQ-1485.3: below, the name as the code writes it, `raw.orders`, which one click copies.
4. MG-REQ-1485.4: the help says what each part is for in words of a business: `raw`, "your data as they came"; `intermediate`, "your
   workbench"; `gold`, "what your reports see"; the schema, "to group by topic; `main` if you need none".
5. MG-REQ-1485.5: a name taken in that schema is said while it is written, with another one proposed.

- Kind: behavior
- Verify: test `mg_req_1485_table_shown_as_catalog_schema_name`
- Depends: MG-REQ-0387, MG-REQ-0389, MG-REQ-0390
- Decision: 0196

### MG-REQ-1486 · The error is the one of the program that gave it

When DuckDB, Python or the database of a source refuses something of a person, the UI and the terminal MUST show its message as it gave it:

1. MG-REQ-1486.1: word for word and in its language, so that it can be searched for, with the file and the line, and one click that opens
   them. Only values of personal columns and secrets are taken out (MG-REQ-1002, MG-REQ-1404).
2. MG-REQ-1486.2: apart from it, in the language of the person, what Mergus knows of the cause, such as "`raw.orders` was moved to
   `raw.shop.orders`", and nothing when it knows nothing.

- Kind: behavior
- Verify: test `mg_req_1486_error_shown_as_it_was_given`
- Depends: MG-REQ-1318, MG-REQ-0390
- Decision: 0196
