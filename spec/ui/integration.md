---
id: ui-integration
title: UI architecture, ecosystem rule, two modes and security
crate: none
phase: "0.10"
status: draft
depends_on: [contracts-overview]
---

# UI integration

The UI answers "are my data OK?" in three seconds and leads to cause and action. It lets the
user write transformations step by step (MG-REQ-1408), observes and operates. The code it
writes lives in the project's files, so Git stays the source of truth. It is part of the MVP:
phase 0.10 brings the host, the step editor, runs and the rest of the experience.

Ecosystem rule, agreed with Menura: **the host is the only owner of the experience. Modules
contribute isolated pieces declared in a manifest and data through contracts, share a design
published as W3C design tokens, reference objects by stable identifiers, never import
another module's code or read its internal data, and never show what the user cannot see.**

| | Standalone (`mergus ui`) | Integrated (inside the host) |
|---|---|---|
| Frame | Mergus mini-host | The host's |
| Style | Mergus tokens | Host tokens |
| Sign-in | Local token link; OIDC in server mode | The host's; Mergus never authenticates |

### MG-REQ-1401 · Contracts only

The UI MUST consume only public contracts: the Mergus HTTP API (OpenAPI), the event stream
(Server-Sent Events) and Arrow IPC for data. It MUST contain no business logic and keep no
state of its own; views read the ops tables.

- Kind: behavior
- Verify: review `ui-contracts-only`

### MG-REQ-1402 · Same pieces in both modes

The mini-host MUST implement the same UI manifest and message protocol as the ecosystem
host, so that every piece works unchanged in both modes. Pieces MUST use only semantic
design tokens, never fixed colors, fonts or sizes.

- Kind: behavior
- Verify: test `mg_req_1402_pieces_mount_in_reference_host`

### MG-REQ-1403 · Isolated, validated, lazy pieces

Each piece MUST run isolated (Web Component with Shadow DOM or iframe), validate every
message against its schema and origin, load lazily, declare its required permissions and the
minimum host version, and meet size and first-paint budgets checked in CI.

- Kind: behavior
- Verify: test `mg_req_1403_piece_isolation_and_budgets`

### MG-REQ-1404 · What cannot be seen does not appear

The UI MUST NOT show objects, links or counts the user is not authorized for; every link is
re-authorized at its destination; Menura's compiled SQL is never shown to end users; `pii`
columns are masked unless explicitly permitted.

- Kind: behavior
- Verify: test `mg_req_1404_unauthorized_objects_absent`

### MG-REQ-1405 · Actions go through the runtime

Every UI action that changes something MUST go through the same runtime as the CLI, with
confirmation, an idempotency key and audit, and MUST show its equivalent CLI command.

- Kind: behavior
- Verify: test `mg_req_1405_ui_action_equals_cli`

### MG-REQ-1406 · Self-contained and private

The UI MUST load no third-party scripts, fonts or CDNs, use a strict content security policy,
send no telemetry and work without internet.

- Kind: behavior
- Verify: test `mg_req_1406_ui_offline_and_strict_csp`

### MG-REQ-1407 · Trusted ecosystem pieces

The mini-host MUST mount a piece of another module (for example the shared AI chat) only when
the host's or the installation's UI manifest declares it, with its origin and integrity hash;
it MUST never load an undeclared piece. Declared pieces follow MG-REQ-1403 to MG-REQ-1405; this
is the only exception to "no third-party scripts" of MG-REQ-1406.

- Kind: behavior
- Verify: test `mg_req_1407_only_declared_pieces_mount`
- Depends: MG-REQ-1402, MG-REQ-1406
- Decision: 0008

### MG-REQ-1408 · Transformations written step by step

In the UI the user MUST write only the transformation of each step, never a function, a
variable or a file; Mergus writes and maintains the code around it:

1. MG-REQ-1408.1: a model is shown as its ordered steps, each with its engine (DuckDB SQL or
   Polars) and its transformation; the user adds, edits, reorders and deletes
   steps, in any number and any order of engines;
2. MG-REQ-1408.2: Mergus saves the model as the project file that `model/steps.md` defines,
   through the step operations of MG-REQ-0377, and shows a file edited by hand as its steps
   again;
3. MG-REQ-1408.3: saving is an action of MG-REQ-1405: it goes through the runtime, is audited,
   and shows its equivalent CLI command;
4. MG-REQ-1408.4: the user picks the engine of each step and never the kind of model. In a
   DuckDB step the user sees and writes only SQL. The import lines are shown once, above the
   steps, and cannot be edited;
5. MG-REQ-1408.5: above each step the UI shows what it reads, the name of the step before it
   with its columns, and below it the name its result is saved under and the step that
   reads it. Both are labels, not part of the text. A new step opens with the template of
   MG-REQ-0377.2, and nothing in the text is locked;
6. MG-REQ-1408.6: each step shows its result on all rows (MG-REQ-0680), read on demand as
   the user scrolls. A step that fails shows its error in place, and the steps after it are
   shown as not computed;
7. MG-REQ-1408.7: deleting or moving a step, deleting every step and changing what the first
   step reads take effect after 5 seconds. Until then the step stays in place with a
   countdown and an undo action, nothing is written, and the UI names the steps and the
   models that read a column the change removes. After that, the editor's undo restores the
   steps while the model stays open.

- Kind: behavior
- Verify: test `mg_req_1408_steps_edited_in_the_ui`
- Decision: 0078, 0106

### MG-REQ-1409 · The signed-in user is the actor

Every UI action MUST reach the runtime with the `actor` of MG-REQ-0264 set by the host, or by
the mini-host in standalone mode, from the user signed in: kind `person` and the host's
identifier of that user. An agent acting through the UI or the MCP adapter has kind `agent`
and `on_behalf_of` the signed-in person. The UI never lets the user type an actor.

- Kind: behavior
- Verify: test `mg_req_1409_ui_action_records_signed_in_user`
- Depends: MG-REQ-1108
- Decision: 0081

### MG-REQ-1410 · Users and roles belong to the host

Mergus MUST keep no users, roles or permissions of its own:

1. MG-REQ-1410.1: inside the host, the host signs the user in and decides what the user may
   see and do; Mergus applies its answer (MG-REQ-1404) and checks it again at every action
   (MG-REQ-1405);
2. MG-REQ-1410.2: standalone, every person who signs in to the mini-host (the local token
   link, or OIDC in server mode) may see and do everything. Restricting who sees or does what
   needs the host;
3. MG-REQ-1410.3: the UI, the CLI and the documentation say so where access is configured.

- Kind: behavior
- Verify: test `mg_req_1410_no_users_or_roles_in_mergus`
- Decision: 0082

