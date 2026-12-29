---
id: ui-table-names
title: Where a table goes, shown in full, and errors as they are
crate: mergus-http
phase: "0.12"
status: draft
depends_on: [project-names, ui-model-studio]
---

# Where a table goes

```
Catalog            Schema      Name
[ raw          ]   [ shop ]        [ orders ]
What you load,     Where it        What you
as it came         comes from      call it
```

### MG-REQ-1485 · Every table is shown by its whole name

Wherever a table is made or moved, the UI MUST show its two parts in one row, in this order, each with one line of help:

1. MG-REQ-1485.1: when data are added the first is `raw`; the name is proposed (MG-REQ-1451.3), with the connection before it when another one has it (MG-REQ-0387.2).
2. MG-REQ-1485.2: for a new model the first is `intermediate`, or `gold` when the person chooses it, and the second the name. The row says the files that it makes and their folder, which can be changed.
3. MG-REQ-1485.3: below, the whole name, `raw.orders`, which one click copies.
4. MG-REQ-1485.4: the help says what each part is for in words of a business: `raw`, "your data as they came"; `intermediate`, "the
   steps in between"; `gold`, "what your reports see".
5. MG-REQ-1485.5: a name taken in that schema is said while it is written, with another one proposed.

- Kind: behavior
- Verify: test `mg_req_1485_table_shown_by_its_whole_name`
- Phase: 0.11
- Depends: MG-REQ-0387, MG-REQ-0389, MG-REQ-0390
- Decision: 0196, 0200, 0201

### MG-REQ-1486 · The error is the one of the program that gave it

When DuckDB, Python or the database of a source refuses something of a person, the UI and the terminal MUST show its message as it gave it:

1. MG-REQ-1486.1: word for word and in its language, so that it can be searched for, with the file and the line, and one click that opens
   them. Secrets are taken out (MG-REQ-1002), and where the table has a personal column
   the text is that of MG-REQ-1038.2.
2. MG-REQ-1486.2: apart from it, in the language of the person, what Mergus knows of the cause, such as "`raw.order` is now
   `raw.orders`", and nothing when it knows nothing.

- Kind: behavior
- Verify: test `mg_req_1486_error_shown_as_it_was_given`
- Depends: MG-REQ-1318, MG-REQ-0390
- Decision: 0196, 0201
