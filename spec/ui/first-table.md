---
id: ui-first-table
title: From a file or a database to a verified, published table
crate: none
phase: "0.11"
status: draft
depends_on: [ui-api, extract-excel, extract-files, extract-sources]
---

# From a file or a database to a table

A person with a file, or with access to a database, and no technician gets a verified, published table in a few minutes. Mergus
invents nothing on the way: it shows what it read, asks nothing it can leave for later, and every choice is
written in the project's files. A first dashboard belongs to Menura and Ceyx, which read the
published catalog.

```
a file, or a database and its tables → what Mergus read → save → load ( → test → publish, now or later)
```

### MG-REQ-1451 · The flow in the UI

"Add data" MUST take one or many CSV, TSV, Parquet, JSON or Excel files, or a folder, dropped or
chosen, and lead to their saved tables (MG-REQ-0464) and, when the person wants it, published:

1. MG-REQ-1451.1: the frame of the mini-host takes the file (MG-REQ-1457.5) and streams it to the
   local server, never held whole in the browser or
   in memory, and kept in the work folder (MG-REQ-0540) only until it is loaded: from then on its rows are in raw. Its connection has no `location`, and
   loads again only when a person brings another file. A file over 5 GB is refused with the way to load it from its place, by its path.
2. MG-REQ-1451.2: Mergus shows the tables it proposes, with the matrix of MG-REQ-0464.3, the
   sheet, header or dialect it found, the first 100 rows, each column
   with its inferred type and how many of all the values fit it, and a lock on the
   columns that look personal (MG-REQ-1032). The file is read whole for this, not a sample.
3. MG-REQ-1451.3: nothing is asked (the whole name is shown, MG-REQ-1485). Mergus proposes the name of the table, its columns, the key and, for
   each column, a type that all its values fit; one click saves. Whoever wants changes any of them there,
   or later (MG-REQ-1473); a type that some value does not fit shows those cells and is not accepted.
   A column that looks personal is left out and waits (MG-REQ-0406), and one line says which; it is
   never proposed as the key, and a table with no key loads whole (MG-REQ-0469.3).
4. MG-REQ-1451.4: the person chooses between "Save the data" and "Publish", and nothing asks for the
   second. "Save the data" writes the source file only and loads its tables into raw: no model, no
   test, nothing published. They stay in the tree of stored tables (MG-REQ-1466), to be queried, read by any
   model, or published any day from their page, which then writes the same files as here.
   "Publish" writes the source file, a gold model that selects by name the
   columns that do not wait, with its declaration (MG-REQ-0609) and its key when there is one, then runs them in the
   environment that the button names (MG-REQ-1474). The files are the ones MG-REQ-1452 writes, and the page shows them. In a
   project without metrics it publishes as MG-REQ-0751 says: it never asks for a semantic model,
   and works with no Menura and no network.
5. MG-REQ-1451.5: it ends at the page of the saved or published table, with its number of rows equal to
   that of the file, or at the error with the row and the column of the file. What was
   confirmed is kept, so a second try starts from there. Leaving before either button writes no
   source file and keeps a draft (MG-REQ-1443.4); discarding the draft removes the file from the work folder.
6. MG-REQ-1451.6: adding a newer file of the same table goes to that table, by the rules of file
   sources (MG-REQ-0453).

- Kind: behavior
- Verify: test `mg_req_1451_file_to_published_table`
- Depends: MG-REQ-0461, MG-REQ-0464, MG-REQ-1452, MG-REQ-1032, MG-REQ-0751
- Decision: 0144, 0173, 0201

### MG-REQ-1452 · The same flow in the terminal

`mergus add source <name> --from <file or folder> [--sheet <name>] [--gold] [--yes]` MUST do the
same as MG-REQ-1451.2 to .4 without running anything: it shows what it read, writes the files, which
`mergus validate` accepts, and names each column that waits for a decision with the lines that decide it
(MG-REQ-0406.2). On a terminal it lets the person change what it proposes; without one it needs
`--yes`, which accepts it. `--dry-run` shows the files and
writes none. Without `--gold` it writes the source file only, as "Save the data" does; with it, also
the model with its declaration. For the same file and answers, the UI and the terminal write the same bytes.

- Kind: behavior
- Verify: test `mg_req_1452_add_source_from_a_file`
- Depends: MG-REQ-1304, MG-REQ-0464
- Decision: 0144, 0201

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
   phase 0.11. An engine that a later phase adds appears there without a change of the screen.
   One that is not read yet is not shown.
   "Add data" groups what it offers by the kinds of MG-REQ-1466.1, and a new kind of source brings its group.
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
   chosen. The number of tables chosen and the sum of their rows stand beside "Load". Listing reads the catalog of the database only.
5. MG-REQ-1459.5: "Save the connection" writes the source file, with the tables chosen or with none, which
   is valid, and asks nothing else. Its tables are then in the tree of MG-REQ-1466, where any of them
   is loaded or published the day it is needed. The key is the primary key, or none; a column that looks
   personal waits as in MG-REQ-1451.3. A table of more than one million rows by the estimate is loaded as
   incremental (MG-REQ-0412) when it has a key and a column fits, and one line says so, with its reason.
6. MG-REQ-1459.6: tables chosen are loaded into raw. "Publish" also writes the gold models with the declarations of
   MG-REQ-1451.4. The page shows the files, and it ends as MG-REQ-1451.5 does.
7. MG-REQ-1459.7: `mergus add source <name> --engine <engine> --tables <schema.table>,…`, with
   `--location` for a file and the connection taken from the secret `<name>`, does points 3 to 6
   without running anything, as MG-REQ-1452 does. For the same answers both write the same bytes.
   No option takes a password or an address that holds one.

- Kind: behavior
- Verify: test `mg_req_1459_database_connected_and_loaded`
- Depends: MG-REQ-0196, MG-REQ-0402, MG-REQ-0409, MG-REQ-1009, MG-REQ-1032, MG-REQ-1451, MG-REQ-1452
- Decision: 0169, 0185, 0201
