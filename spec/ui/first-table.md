---
id: ui-first-table
title: From a file or a database to a verified, published table
crate: none
phase: "0.10"
status: draft
depends_on: [ui-api, extract-excel, extract-files, extract-sources]
---

# From a file or a database to a table

A person with a file, or with access to a database, and no technician gets a verified, published table in a few minutes. Mergus
invents nothing on the way: it shows what it read, the person confirms, and every choice is
written in the project's files. A first dashboard belongs to Menura and Ceyx, which read the
published catalog.

```
a file, or a database and its tables → what Mergus read → confirm → load ( → test → publish, now or later)
```

### MG-REQ-1451 · The flow in the UI

"Add data" MUST take one or many CSV, TSV, Parquet, JSON or Excel files, or a folder, dropped or
chosen, and lead to their saved tables (MG-REQ-0464) and, when the person wants it, published:

1. MG-REQ-1451.1: the frame of the mini-host takes the file (MG-REQ-1457.5) and streams it to the
   local server, never held whole in the browser or
   in memory, and copied to `data/<source>/` of the project under its own name. An existing file
   with other content is never replaced without asking. A file over 5 GB is refused with the
   way to place it by hand.
2. MG-REQ-1451.2: Mergus shows the tables it proposes, with the matrix of MG-REQ-0464.3, the
   sheet, header or dialect it found, the first 100 rows, each column
   with its inferred type and how many of all the values fit it, and the PII findings
   (MG-REQ-1032) with the action proposed. The file is read whole for this, not a sample.
3. MG-REQ-1451.3: the person confirms or changes the name of the table, its columns and types,
   the key and the PII actions. Nothing is loaded before every finding of PII has a decision.
   A type that some value does not fit shows those cells and is not accepted. Only what needs a
   decision is asked, each as one question with its answers as buttons and the cell in question;
   when nothing does, one click saves or publishes.
4. MG-REQ-1451.4: the person chooses between "Save the data" and "Publish", and nothing asks for the
   second. "Save the data" writes the source file only and loads its tables into raw: no model, no
   test, nothing published. They stay in the tree of stored tables (MG-REQ-1466), to be queried, read by any
   model, or published any day from their page, which then writes the same files as here.
   "Publish" writes the source file, a gold model that selects the confirmed
   columns by name, and tests `not_null` and `unique` for the key, then runs them in the
   environment shown. The files are the ones MG-REQ-1452 writes, and the page shows them. In a
   project without metrics it publishes as MG-REQ-0751 says: it never asks for a semantic model,
   and works with no Menura and no network.
5. MG-REQ-1451.5: it ends at the page of the saved or published table, with its number of rows equal to
   that of the file, or at the error with the row and the column of the file. What was
   confirmed is kept, so a second try starts from there. Leaving before either button writes no
   source file and keeps a draft (MG-REQ-1443.4); discarding the draft removes the copy of the file.
6. MG-REQ-1451.6: adding a newer file of the same table goes to that table, by the rules of file
   sources (MG-REQ-0453).

- Kind: behavior
- Verify: test `mg_req_1451_file_to_published_table`
- Depends: MG-REQ-0461, MG-REQ-0464, MG-REQ-1452, MG-REQ-1032, MG-REQ-0751
- Decision: 0144, 0173

### MG-REQ-1452 · The same flow in the terminal

`mergus add source <name> --from <file or folder> [--sheet <name>] [--gold <schema>] [--yes]` MUST do the
same as MG-REQ-1451.2 to .4 without running anything: it shows what it read, asks for the
decisions and writes the files, which `mergus validate` accepts. Without a terminal it needs
`--yes`, which accepts the types and the key found and stops, with its own next free `MG-14xx`
code, when a column is a finding of PII: a person decides that. `--dry-run` shows the files and
writes none. Without `--gold` it writes the source file only, as "Save the data" does; with it, also
the model and its tests. For the same file and answers, the UI and the terminal write the same bytes.

- Kind: behavior
- Verify: test `mg_req_1452_add_source_from_a_file`
- Depends: MG-REQ-1304, MG-REQ-0464
- Decision: 0144

### MG-REQ-1453 · Minutes, measured

On the CI machine, from the drop of a CSV file of 100 MB to its published table, without the time
a person takes to answer, MUST take under 60 seconds, and an `.xlsx` file of 20 MB under 60
seconds. The benchmark fails above it, or when it is 10 % slower than the last release.

- Kind: behavior
- Verify: test `mg_req_1453_file_to_table_under_a_minute`
- Depends: MG-REQ-1451
- Decision: 0144

### MG-REQ-1459 · A database connected from the UI

"Add data" MUST offer, beside the files, each database that this version of Mergus reads
(MG-REQ-0409.4), and lead a person who never used a terminal from there to the loaded tables:

1. MG-REQ-1459.1: the list is that of the engines Mergus reads, PostgreSQL and DuckDB files in
   phase 0.10. An engine that a later phase adds appears there without a change of the screen.
   One that is not read yet is not shown.
2. MG-REQ-1459.2: for PostgreSQL the form asks for host, port, database, user and password, with
   the usual port filled and TLS required, or for one address that holds them all. For a DuckDB
   file it asks for the file. The whole connection is one secret, stored as MG-REQ-1009 says; the
   form is never filled again with it.
3. MG-REQ-1459.3: nothing is written before the connection answers, read-only
   (MG-REQ-0429). When it does not, the error says which part is wrong (the address, the network,
   the password, TLS, the permission; for a file: the file, its format, the permission) and
   what to do, with no part of the secret. A user that
   may write in the database is accepted, with the statements that make one that only reads.
4. MG-REQ-1459.4: the tables and views that the user of the database may read are listed by schema,
   with search, their columns, and their number of rows as the database estimates it, and none is
   chosen. Listing reads the catalog of the database only.
5. MG-REQ-1459.5: for each table chosen, the key comes from its primary key or is asked. The columns
   are shown with their types and the findings of PII (MG-REQ-1032), and each finding has a
   decision before anything is loaded. A table of more than one million rows by the estimate is
   proposed as an incremental load (MG-REQ-0412) when a column fits, with its reason.
6. MG-REQ-1459.6: the two buttons are those of MG-REQ-1451.4. "Save the data" writes the source
   file with the tables chosen (MG-REQ-0402) and loads them into raw. "Publish" also writes the gold models and the tests of
   MG-REQ-1451.4. The page shows the files, and it ends as MG-REQ-1451.5 does.
7. MG-REQ-1459.7: `mergus add source <name> --engine <engine> --tables <schema.table>,…`, with
   `--location` for a file and the connection taken from the secret `<name>`, does points 3 to 6
   without running anything, as MG-REQ-1452 does. For the same answers both write the same bytes.
   No option takes a password or an address that holds one.

- Kind: behavior
- Verify: test `mg_req_1459_database_connected_and_loaded`
- Depends: MG-REQ-0196, MG-REQ-0402, MG-REQ-0409, MG-REQ-1009, MG-REQ-1032, MG-REQ-1451, MG-REQ-1452
- Decision: 0169
