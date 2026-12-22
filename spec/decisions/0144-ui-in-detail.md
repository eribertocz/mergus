# 0144 · The UI in detail: a local server, one API, own map, and a file becomes a table

- Status: accepted
- Date: 2026-12-22
- Context for: phases 0.10 and 0.11, `ui/`, `extract/excel.md`, MG-REQ-0188, #721, #773

## Context
The rules of the UI were one sentence each: they named sections and qualities, not what a person
sees, what the server accepts or how it is tried. The owner asked for phase 0.10 to be specified
ahead, explicit and at the highest level. Two answers waited for it: the names of the design
tokens (#721) and the path from a file to a table, Excel included (#773, owner, 2026-12-18).

## Decision
- **The bar is a rule.** The owner asked for world-class engineering and interface as a rule. A
  wish cannot be reviewed, so it is written as points a review can refuse (MG-REQ-0017) and as
  what every screen shows before it is ready (MG-REQ-1455).
- **Local only.** `mergus ui` serves the user's own machine. A server for other machines needs
  sign-in and permissions, and stays server mode (1.4). A local port is still reachable by any web
  page and process of the machine, so it has a one-time token, a session cookie and checks of
  `Host` and `Origin` (MG-REQ-1431).
- **One API, from one document.** The API is written first in OpenAPI and carries the documents the
  commands already print. MG-REQ-0188 moves from 1.1 to 0.10 for it.
- **Web Components with Lit, TypeScript and Vite.** The pieces must live in another host, so they
  are the browser's own standard and not a framework's. Libraries are few and named.
- **Mergus draws its own map.** The layered layout is small, must be the same on every machine and
  must hold 10,000 models. The known libraries are unmaintained, heavy or under a license outside
  the list.
- **The UI is built once and embedded.** A Rust build without Node keeps working, and only the
  release needs the real files.
- **Token names are Ceyx's** (#721, option 1). The manifest and messages of a piece are Mergus's
  own at version 0.x until Ceyx publishes its contract.
- **Impact without Menura's contract.** Mergus shows what it knows and says that metrics are not
  known. It never waits for a neighbor nor hides the gap.
- **Excel moves from 0.12 to 0.10**, read with `calamine` and not with DuckDB's extension, which
  loses values in silence (see `extract/excel.md`). A folder of files is grouped into tables by
  its columns, by a fixed rule that the person confirms, never from one sample file.
- **A file becomes a table by confirmed choices**, written in ordinary project files; no hidden
  default model and no dashboard (#773).

## Consequences
- The UI takes two versions (owner, 2026-12-22): 0.10 to see and trust the data, 0.11 to change
  them with confidence. No rule is cut. Every later version moves one number and five days: what
  an earlier decision, issue or comment calls 0.11, 0.12, 0.13 or 0.14 is now 0.12, 0.13, 0.14 or
  0.15, and 1.0 is due on 2027-01-30.
- The specification of 0.10 enters `main` before 0.9 is released, as an exception for text alone
  (owner, 2026-12-22); its code waits for the release run of 0.9.
- The sketch the owner approved on 2026-12-22 gives the look: deep green frame, red for failures
  alone, light and dark, code under the buttons and always in view. It serves the business
  person and the technician on the same screen.
- The repository gains `ui/`, a Node toolchain in CI and the check `ui`; the workflow changes need
  an owner-authorized issue.
- A binary grows by at most 6 MB.
