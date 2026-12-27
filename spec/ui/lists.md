---
id: ui-lists
title: Connections and Models, the two lists
crate: none
phase: "0.10"
status: draft
depends_on: [ui-sections, ui-first-table, ui-map]
---

# Connections and Models

Two sections are a list that leads to a page. Each answers its question without opening anything:
what needs a person comes first, the rest is quiet.

### MG-REQ-1478 · Connections: where the data comes from

The section Connections MUST show each source of the project and whether it works:

1. MG-REQ-1478.1: one row for each: the icon of its kind, its name, how many tables it brings and when it last
   loaded. One that failed or does not answer comes first, with the cause in words. The main button is
   "Add data" (MG-REQ-1451, MG-REQ-1459). Listing opens no connection: the state is that of its last load
   or its last check, with when.
2. MG-REQ-1478.2: the page of a connection has "Check the connection", which answers with the errors of
   MG-REQ-1459.3 and writes nothing, and its tables, each a link to its rows in Stored data, with how it loads in words:
   "whole each time", or "only what is new, by `updated_at`".
3. MG-REQ-1478.3: "Edit" opens the panel of MG-REQ-1473.6, the same one as in Stored data. The address is shown
   without its password, which is never shown.
4. MG-REQ-1478.4: a source of files says there which sheets nothing reads (MG-REQ-0462.5), with "Add it", which opens
   "Add data" on that sheet, and "Leave it", which says it no more.
5. MG-REQ-1478.5: a double click on a connection of the map opens this page (MG-REQ-1448.9).

- Kind: behavior
- Verify: test `mg_req_1478_connections_listed_checked_and_edited`
- Depends: MG-REQ-0462, MG-REQ-1421, MG-REQ-1459, MG-REQ-1473
- Decision: 0177, 0179, 0185

### MG-REQ-1482 · What was brought by mistake is removed

A person MUST be able to remove a raw table, or a connection with all its tables, from Connections, from Stored
data and with `mergus remove source <name> [--table <table>]`. The source itself is never touched:

1. MG-REQ-1482.1: when a model reads the table, nothing is removed, and the answer names those models: the next
   free `MG-14xx` code, exit code 1. A connection is removed whole or not at all;
2. MG-REQ-1482.2: before it acts it shows the rows and the size of each table and until when the removal can be undone.
   It says so when the source does not answer or its file is gone, because the data could not be brought again.
   `--dry-run` and `--json` give the same, and without a terminal the command needs `--yes`;
3. MG-REQ-1482.3: the table leaves the source file (MG-REQ-1434) and raw in one operation. Its versions stay as long as
   those of any other load (MG-REQ-0516), and then its files are deleted; until that day "Undo" brings the table
   back with its data;
4. MG-REQ-1482.4: removing a connection also deletes its secret from the keychain, when no other source names it, and
   its triggers (MG-REQ-0733), which the answer lists. "Undo" asks for the secret again;
5. MG-REQ-1482.5: the audit log records who removed what (MG-REQ-1054). A program with no person never removes
   (MG-REQ-1471).

- Kind: behavior
- Verify: test `mg_req_1482_raw_table_and_connection_removed`
- Depends: MG-REQ-0516, MG-REQ-1054, MG-REQ-1434, MG-REQ-1478
- Decision: 0185

### MG-REQ-1479 · Models: which ones there are

The section Models MUST list every model of the project, those that nothing stores too:

1. MG-REQ-1479.1: one group for each folder directly under `models/` in the order
   of the flow, then "Intermediate", with the models in no such folder and those of a folder of that name, and then Gold, each
   with its number. A row has the icon of
   its engine, its name, its state in words when it is not healthy, its rows and until when its data reach. The
   rows of a model computed when it is read are "computed when read", never 0. From phase 0.11 the groups are the folders of the
   person (MG-REQ-1468.2), and a row says the catalog and schema of its model.
2. MG-REQ-1479.2: those that failed or warn come first; the others go by name. One search, with filters by
   layer and state, covers every group. With 10,000 models it opens under 1 second.
3. MG-REQ-1479.3: a row opens the page of the model (MG-REQ-1465). In phase 0.10 nothing here creates or
   changes one, and the empty list gives the command that makes the first.

- Kind: behavior
- Verify: test `mg_req_1479_models_listed_with_their_state`
- Depends: MG-REQ-1421, MG-REQ-1465
- Decision: 0177, 0185, 0195
