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

Wherever a table is made or moved, the UI MUST show its three parts in one row, in this order, each with one line of help:

1. MG-REQ-1485.1: when data are added the first is `raw` and the second the connection, which is given once; the name is proposed (MG-REQ-1451.3).
2. MG-REQ-1485.2: for a new model the first is `intermediate`, or `gold` when the person chooses it, the second is a group that exists or a new one, and the third the name. The
   row says the file that it makes (MG-REQ-0387).
3. MG-REQ-1485.3: below, the name as the code writes it, `raw.shop.orders`, which one click copies.
4. MG-REQ-1485.4: the help says what each part is for in words of a business: `raw`, "your data as they came"; `intermediate`, "the
   steps in between"; `gold`, "what your reports see"; the group, "what it is about: sales, customers".
5. MG-REQ-1485.5: a name taken in that group is said while it is written, with another one proposed.

- Kind: behavior
- Verify: test `mg_req_1485_table_shown_by_its_whole_name`
- Phase: 0.11
- Depends: MG-REQ-0387, MG-REQ-0389, MG-REQ-0390
- Decision: 0196, 0200

### MG-REQ-1486 · The error is the one of the program that gave it

When DuckDB, Python or the database of a source refuses something of a person, the UI and the terminal MUST show its message as it gave it:

1. MG-REQ-1486.1: word for word and in its language, so that it can be searched for, with the file and the line, and one click that opens
   them. Only values of personal columns and secrets are taken out (MG-REQ-1002, MG-REQ-1404).
2. MG-REQ-1486.2: apart from it, in the language of the person, what Mergus knows of the cause, such as "`raw.shop.order` is now
   `raw.shop.orders`", and nothing when it knows nothing.

- Kind: behavior
- Verify: test `mg_req_1486_error_shown_as_it_was_given`
- Depends: MG-REQ-1318, MG-REQ-0390
- Decision: 0196
