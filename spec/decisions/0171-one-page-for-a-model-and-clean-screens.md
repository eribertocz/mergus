# 0171 · One page for a model, one editor, and screens the owner sees before they enter

- Status: accepted
- Date: 2026-12-25
- Amends: 0128, 0144
- Rules: MG-REQ-0377, MG-REQ-0386, MG-REQ-0676, MG-REQ-1408, MG-REQ-1421, MG-REQ-1428, MG-REQ-1429,
  MG-REQ-1443, MG-REQ-1446, MG-REQ-1448, MG-REQ-1449, MG-REQ-1454, MG-REQ-1460, MG-REQ-1464 to
  MG-REQ-1468

## Context
A prototype of the UI of 0.10 and 0.11 was built and tried from 2026-12-24 to 2026-12-25, before any
code. The owner approved it on 2026-12-25 as the direction, with two conditions: every screen is shown to
them while it is built, for their yes, and not to overwhelm with information comes first.

What the prototype taught:
- An editor made of a list of steps, with forms for fourteen quick actions, stood in the way of the
  person who writes models, who knows SQL or Polars.
- The summary page that a node of the map opened repeated the panel and the editor and confused: 211
  words before the data. The page that only looks has 172, most of them the rows, and the panel of a
  model went from 86 words to 27.
- The nodes of the map with state, rows and history in each made the map hard to read.

## Decision
- A model has one page. It opens to look; "Edit" opens one editor with the whole code, and closing it
  loses nothing. The quick actions are retired and the step list goes.
- The map draws layers as columns and nodes of one line. The panel answers at a glance and keeps
  the rest closed. A section Data shows what is stored.
- Drafts are kept by themselves, apart from `models/`. Publishing takes exactly what ran, with what
  it needs, all or nothing.
- No screen enters without the owner's yes on its real pictures (MG-REQ-1464).

## Alternatives
- Steps beside the code, or a switch between form and code: two ways to do the same, one of them
  always half made (MG-REQ-0017).
- Approving the prototype once and building all of it: a drawing does not show how a screen
  behaves with real data.

## Consequences
- The operations on single steps of MG-REQ-0377.1 to .6 have no caller outside their tests: the UI was to be
  the one, and the MCP adapter offers the commands of the CLI. #863 deletes them in 0.11. The
  reader of the parts of a query stays: `fmt`, `preview` and the plan use it.
- The preset functions stay (`model/presets.md`): they are called from code. Their need without quick
  actions is reviewed before #862 is implemented.
- The format of a `.sql` model does not change. From 0.11 a part need not read the one before it.
- Not chosen yet: lines or bands between the layers of the map. The owner decides with the real map.
