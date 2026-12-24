---
id: ui-map
title: The map of the data, its lenses, its side panel and column lineage
crate: none
phase: "0.10"
status: draft
depends_on: [ui-sections, observability-insight]
---

# Map

The map draws the project as a graph that flows from left to right: sources, raw tables, models,
gold tables and, when the pinned Menura gives them, the metrics that read them.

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

1. MG-REQ-1448.1: a node shows its name, kind, state with icon and word, rows, time of its last
   data and a line of its last 20 runs. An edge shows the rows and the time of the last run when
   it is selected.
2. MG-REQ-1448.2: the place of every node is computed from the graph alone, so that the same
   project gives the same map on any machine, and adding a model moves only its neighbors.
3. MG-REQ-1448.3: choosing a node keeps it and everything upstream and downstream and fades the
   rest; "focus" shows only them, to a depth of one, two or all.
4. MG-REQ-1448.4: past 300 visible nodes the map groups them by folder; a group shows its worst
   state and opens in place. Zoom, a small map of the whole, and filters by state, folder, tag,
   owner and kind apply at any size.
5. MG-REQ-1448.5: with 10,000 models it opens under 1 second and moves at 60 frames per second
   on the reference machine of the CI (MG-REQ-1438.4).
6. MG-REQ-1448.6: "as table" shows the same nodes, filters and lens as a table, with the same
   actions, and is what a screen reader meets first. With the keyboard, the arrows go along
   the edges.
7. MG-REQ-1448.7: during a run, the nodes change as their steps do (MG-REQ-1432).

- Kind: behavior
- Verify: test `mg_req_1448_map_draws_the_project_graph`
- Depends: MG-REQ-1432, MG-REQ-1121
- Decision: 0144

### MG-REQ-1449 · The side panel of a node

Choosing a node MUST open a panel beside the map, which stays in place, with tabs that load when
they are opened:

1. MG-REQ-1449.1: summary: description, owner, state with its reason, freshness, rows, columns
   with their types, tests and labels, and who reads it;
2. MG-REQ-1449.2: code: the steps of the model, read only, with "Edit" to the step editor
   from phase 0.11 (MG-REQ-1408), the path of the file and the way to open it in the user's own editor;
3. MG-REQ-1449.3: data: the rows of the table at the manifest shown, 100 at a time, with sort and
   filter done by DuckDB on all rows, never on those loaded, and personal columns masked
   (MG-REQ-1404);
4. MG-REQ-1449.4: quality: each test with its last results and its failing rows, and the
   monitors with their history;
5. MG-REQ-1449.5: runs: the last runs of the node, and why each ran or was reused;
6. MG-REQ-1449.6: lineage: MG-REQ-1450 for one of its columns.

- Kind: behavior
- Verify: test `mg_req_1449_node_panel_shows_code_data_and_quality`
- Depends: MG-REQ-1448
- Decision: 0144

### MG-REQ-1450 · Lineage of a column

Choosing a column MUST draw, on the map, the path of that column from its raw columns to the last
gold columns that use it:

1. MG-REQ-1450.1: the path is that of `mergus lineage <table.column>`, both ways, with the
   version or the load of each node (MG-REQ-1122.3).
2. MG-REQ-1450.2: for each hop, the text of the step that computes it is shown with the
   expression marked, and whether the column is copied, computed or only used to join, filter or
   group.
3. MG-REQ-1450.3: where the lineage is known only by table, as in a Polars model, the edge is
   dashed and says so. A path is never drawn as complete when it is not.
4. MG-REQ-1450.4: "what breaks if I change it" lists the models, tests and gold columns that use
   it, and is the same list the editor shows before a change (MG-REQ-1408.7).
5. MG-REQ-1450.5: the lineage is copied as a link, and saved as the `mergus_lineage` document or
   as an SVG picture.

- Kind: behavior
- Verify: test `mg_req_1450_column_lineage_drawn_and_explained`
- Depends: MG-REQ-1122, MG-REQ-1448
- Decision: 0144

### MG-REQ-1460 · Every table, model and step is explored, and raw is never changed

A person MUST be able to look at the whole of what each part of the way from raw to gold holds:

1. MG-REQ-1460.1: a raw table, a model of any kind and each step of a model have the same view of their
   rows: all of them, never a sample, read as the person scrolls and never all at once, with the
   number of rows, the columns with their types, a jump to a row number, and sort and filter done by
   the engine on all rows.
2. MG-REQ-1460.2: the rows of a step are those of `mergus preview` (MG-REQ-0680), and those of the last
   step are the result of the model. The view says whether what it shows is published, or computed
   for looking only. A step that is being computed shows its progress and can be stopped.
3. MG-REQ-1460.3: raw is read only: nothing on the screen, and no action of the API, edits, adds or
   deletes a row or a column of it. The view says so in words and gives the way that exists:
   from phase 0.11 "Create a model with these data", whose steps read raw and leave it as it is,
   and before it the command that makes the model.
4. MG-REQ-1460.4: columns that hold personal data in raw are masked as MG-REQ-1404 says, also in a
   filter, which never answers what a masked value is, and in the rows of a step.
5. MG-REQ-1460.5: with 100 million rows the first rows appear in under 1 second, and the memory of
   the page and of the server does not grow with the rows seen.

- Kind: behavior
- Verify: test `mg_req_1460_raw_models_and_steps_explored_read_only`
- Depends: MG-REQ-0680, MG-REQ-1404, MG-REQ-1433, MG-REQ-1449
- Decision: 0169
