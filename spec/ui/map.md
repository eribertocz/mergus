---
id: ui-map
title: The map of the data, its lenses, its side panel and column lineage
crate: none
phase: "0.10"
status: draft
depends_on: [ui-sections, observability-insight]
---

# Flow

The section Flow shows the map of the project. The map draws the project as a graph that flows from left to right: connections, raw tables, the
layers of models, gold tables and, when the pinned Menura gives them, the metrics that read them.

| Lens | Colors each node by | From |
|---|---|---|
| Health (default) | healthy, warning, failing, not published | `mergus status` |
| Freshness | age against its target | manifest, MG-REQ-0731 |
| Duration | time of its last run against its median | `ops.steps` |
| Cost | share of the environment's bytes and time | `ops.steps`, MG-REQ-1503 |
| PII | has personal columns, and what is done with them | manifest labels (MG-REQ-1037) |

### MG-REQ-1448 · The graph

The map MUST draw every source table, raw table, model and gold table of the project, and only
edges that Mergus knows from the plan or the manifest:

1. MG-REQ-1448.1: a node is one line: the icon of its engine and its name. A second line appears only
   when there is something to do or to know: it failed, warns, is late, waits, runs, was
   omitted in the run shown, is affected, or has changes to publish, with icon and word. A node is affected when
   one it reads, directly or not, failed. A node that is well has no word. An edge shows the rows and the time of the last run when it is
   selected. Everything else is in the panel (MG-REQ-1449).
2. MG-REQ-1448.2: the place of every node is computed from the graph and its layers alone, so that
   the same project gives the same map on any machine, and adding a model moves only its neighbors.
3. MG-REQ-1448.3: choosing a node keeps it and everything upstream and downstream, fades the
   rest and does not move the map; "focus" shows only them, to a depth of one, two or all.
4. MG-REQ-1448.4: past 300 visible nodes the map groups them by folder; a group shows its worst
   state and opens in place. Zoom, a small map of the whole, and filters by state, folder, tag,
   owner and kind apply at any size.
5. MG-REQ-1448.5: with 10,000 models it opens under 1 second and moves at 60 frames per second
   on the reference machine of the CI (MG-REQ-1438.4). Its pictures and its tests use projects of 5,
   50, 500 and 2,000 models.
6. MG-REQ-1448.6: "as table" shows the same nodes, filters and lens as a table, with the same
   actions, and is what a screen reader meets first. With the keyboard, the arrows go along
   the edges, and Enter does what a double click does.
7. MG-REQ-1448.7: "Run" shows its plan on the map before anything runs (MG-REQ-1444.4): each node that will run has its place
   in the order, those reused fade, and what stops the run is said. It runs when the person confirms. During a run,
   the nodes change as their steps do (MG-REQ-1432), and choosing one gives its time, its error and its rows.
8. MG-REQ-1448.8: each layer is a column with its name and its number of nodes: Connections, Raw, one
   for each folder directly under `models/` in the order of the flow, and Gold. Models in no
   such folder stand in "Intermediate", with those of a folder of that name, after the others and before Gold. Each column is a
   soft band of color with its title, and no line divides them.
9. MG-REQ-1448.9: one click chooses and opens the panel. A double click opens the thing itself: a
   model its page (MG-REQ-1465), a raw table its rows in Stored data (MG-REQ-1466), a connection its page,
   and a group its nodes, in place.
10. MG-REQ-1448.10: on a narrow screen the map is a list by layers with the same states. Choosing a table shows its
   way: what it comes from above it, and what uses it below.

- Kind: behavior
- Verify: test `mg_req_1448_map_draws_the_project_graph`
- Depends: MG-REQ-1432, MG-REQ-1121
- Decision: 0144, 0177, 0185

### MG-REQ-1449 · The side panel of a node

Choosing a node MUST open a panel beside the map, as tall as what it says and with no tabs, that
answers "is it OK, and what is it?" at a glance:

1. MG-REQ-1449.1: in this order: the name; one line of state with its reason; one sentence that says
   what it holds, from its `description` (MG-REQ-0386) or, with none, from its columns; one button,
   "Open", which does what a double click does (MG-REQ-1448.9); "Comes from" and "Used by", the
   direct ones, each a link; and one line with its rows and the date its data reach.
2. MG-REQ-1449.2: "More details", closed, holds the rest: engine, layer, owner, schedule, tags, labels, each test
   with its last result and the way to its failing rows, the monitors, the last runs and why each ran or
   was reused, and the columns with their types, each with its lineage (MG-REQ-1450). Each part is
   read when it is opened.
3. MG-REQ-1449.3: the other actions are in "⋯" and in the right click, with the same list.
4. MG-REQ-1449.4: when it failed, the state line gives the cause, the first button leads to the way
   out (MG-REQ-1446), and "Open" stands quiet beside it.
5. MG-REQ-1449.5: with "More details" closed it does not scroll at 1440 by 900 nor at 390 by 844, and has at most
   eight controls besides the links of "Comes from" and "Used by". More than five of either are
   the first five and their number.

- Kind: behavior
- Verify: test `mg_req_1449_node_panel_answers_at_a_glance`
- Depends: MG-REQ-0386, MG-REQ-1448
- Decision: 0171

### MG-REQ-1450 · Lineage of a column

"Where does it come from?" on a column of a table MUST list, in words and in order, the path of that column to its raw
columns, and beside it the gold columns that use it. The map draws tables and models, never columns:

1. MG-REQ-1450.1: the path is that of `mergus lineage <table.column>`, both ways, with the
   version or the load of each node (MG-REQ-1122.3).
2. MG-REQ-1450.2: for each hop, the text of the model that computes it is shown with the
   expression marked, and whether the column is copied, computed or only used to join, filter or
   group.
3. MG-REQ-1450.3: where the lineage is known only by table, as in a Python model, the hop
   says so. A path is never shown as complete when it is not.
4. MG-REQ-1450.4: "what breaks if I change it" lists the models, tests and gold columns that use
   it, and is the same list shown before publishing a change (MG-REQ-1467.3).
5. MG-REQ-1450.5: the lineage is copied as a link, and saved as the `mergus_lineage` document or
   as an SVG picture.

- Kind: behavior
- Verify: test `mg_req_1450_column_lineage_drawn_and_explained`
- Depends: MG-REQ-1122, MG-REQ-1448
- Decision: 0144, 0185, 0189

### MG-REQ-1460 · Every table, model and part is explored, and raw is never changed

A person MUST be able to look at the whole of what each part of the way from raw to gold holds:

1. MG-REQ-1460.1: a raw table, a model of any kind and each part of a model (MG-REQ-0625) have the same view of their
   rows: all of them, never a sample, read as the person scrolls and never all at once, with the
   number of rows, the columns with their types, a jump to a row number, and sort and filter done by
   the engine on all rows. A filter that takes long can be stopped, a filter by date takes the
   whole day, and the total of a number column is shown on demand.
2. MG-REQ-1460.2: the rows of a part are those of `mergus preview` (MG-REQ-0680), and those of the model
   are its result. The view says whether what it shows is published, or computed
   for looking only. A part that is being computed shows its progress and can be stopped.
3. MG-REQ-1460.3: raw is read only: nothing on the screen, and no action of the API, edits, adds or
   deletes a row or a column of it. The view says so in words and gives the way that exists:
   from phase 0.11 "Create a model with these data", which reads raw and leaves it as it is,
   and before it the command that makes the model.
4. MG-REQ-1460.4: columns that hold personal data in raw are masked as MG-REQ-1404 says, also in a
   filter, which never answers what a masked value is, and in the rows of a part.
5. MG-REQ-1460.5: with 100 million rows the first rows appear in under 1 second, and the memory of
   the page and of the server does not grow with the rows seen.

- Kind: behavior
- Verify: test `mg_req_1460_raw_models_and_steps_explored_read_only`
- Depends: MG-REQ-0680, MG-REQ-1404, MG-REQ-1433, MG-REQ-1449
- Decision: 0169, 0189
