---
id: ui-first-table
title: From a CSV or Excel file to a verified, published table
crate: none
phase: "0.10"
status: draft
depends_on: [ui-api, extract-excel, extract-files]
---

# From a file to a table

A person with a file and no technician gets a verified, published table in a few minutes. Mergus
invents nothing on the way: it shows what it read, the person confirms, and every choice is
written in the project's files. A first dashboard belongs to Menura and Ceyx, which read the
published catalog.

```
drop a file → what Mergus read: sheet, columns, types, PII → confirm → load → test → publish
```

### MG-REQ-1451 · The flow in the UI

"Add data" MUST take one or many CSV, TSV, Parquet, JSON or Excel files, or a folder, dropped or
chosen, and lead to their published tables (MG-REQ-0464):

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
   when nothing does, one click publishes.
4. MG-REQ-1451.4: "Publish" writes the source file, a gold model that selects the confirmed
   columns by name, and tests `not_null` and `unique` for the key, then runs them in the
   environment shown. The files are the ones MG-REQ-1452 writes, and the page shows them.
5. MG-REQ-1451.5: it ends at the page of the published table, with its number of rows equal to
   that of the file, or at the error with the row and the column of the file. What was
   confirmed is kept, so a second try starts from there.
6. MG-REQ-1451.6: adding a newer file of the same table goes to that table, by the rules of file
   sources (MG-REQ-0453).

- Kind: behavior
- Verify: test `mg_req_1451_file_to_published_table`
- Depends: MG-REQ-0461, MG-REQ-0464, MG-REQ-1452, MG-REQ-1032
- Decision: 0144

### MG-REQ-1452 · The same flow in the terminal

`mergus add source <name> --from <file or folder> [--sheet <name>] [--gold <schema>] [--yes]` MUST do the
same as MG-REQ-1451.2 to .4 without running anything: it shows what it read, asks for the
decisions and writes the files, which `mergus validate` accepts. Without a terminal it needs
`--yes`, which accepts the types and the key found and stops, with its own next free `MG-14xx`
code, when a column is a finding of PII: a person decides that. `--dry-run` shows the files and
writes none. For the same file and answers, the UI and the terminal write the same bytes.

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
