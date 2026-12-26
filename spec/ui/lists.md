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
   MG-REQ-1459.3 and writes nothing, and its tables, each a link to its rows in Data, with how it loads in words:
   "whole each time", or "only what is new, by `updated_at`".
3. MG-REQ-1478.3: "Edit" opens the panel of MG-REQ-1473.6, the same one as in Data. The address is shown
   without its password, which is never shown.
4. MG-REQ-1478.4: a source of files says there which sheets nothing reads (MG-REQ-0462.5), with "Add it", which opens
   "Add data" on that sheet, and "Leave it", which says it no more.
5. MG-REQ-1478.5: a double click on a connection of the map opens this page (MG-REQ-1448.9).

- Kind: behavior
- Verify: test `mg_req_1478_connections_listed_checked_and_edited`
- Depends: MG-REQ-0462, MG-REQ-1421, MG-REQ-1459, MG-REQ-1473
- Decision: 0177, 0179

### MG-REQ-1479 · Models: which ones there are

The section Models MUST list every model of the project, those that nothing stores too:

1. MG-REQ-1479.1: two groups, "Published" (gold) and "Intermediate", each with its number. A row has the icon of
   its engine, its name, its state in words when it is not healthy, its rows and until when its data reach. The
   rows of a model computed when it is read are "computed when read", never 0.
2. MG-REQ-1479.2: those that failed or warn come first; the others go by name. One search filters both
   groups. With 10,000 models it opens under 1 second.
3. MG-REQ-1479.3: a row opens the page of the model (MG-REQ-1465). In phase 0.10 nothing here creates or
   changes one, and the empty list gives the command that makes the first.

- Kind: behavior
- Verify: test `mg_req_1479_models_listed_with_their_state`
- Depends: MG-REQ-1421, MG-REQ-1465
- Decision: 0177
