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
phase 0.10 brings what is needed to see and trust the data, and phase 0.11 what changes them:
the step editor with its quick actions, environments and the time machine.

Ecosystem rule, agreed with Menura: **the host is the only owner of the experience. Modules
contribute isolated pieces declared in a manifest and data through contracts, share a design
published as W3C design tokens, reference objects by stable identifiers, never import
another module's code or read its internal data, and never show what the user cannot see.**

| | Standalone (`mergus ui`) | Integrated (inside the host) |
|---|---|---|
| Frame | Mergus mini-host | Ceyx's, from its version 0.17.0 |
| Style | Mergus tokens | Host tokens |
| Sign-in | Local token link; OIDC in server mode | The host's; Mergus never authenticates |

### MG-REQ-1401 · Contracts only

The UI MUST consume only public contracts: the Mergus HTTP API (OpenAPI), the event stream
(Server-Sent Events) and rows as typed JSON (MG-REQ-1433.2). It MUST contain no business logic and keep no
state of its own; views read the ops tables.

- Kind: behavior
- Verify: review `ui-contracts-only`

### MG-REQ-1402 · Same pieces in both modes

The mini-host MUST implement the same UI manifest and message protocol as the ecosystem
host, so that every piece works unchanged in both modes. Pieces MUST use only semantic
design tokens, never fixed colors, fonts or sizes. In phase 0.10 the host that proves it is a
reference host of the repository, built only from the contracts and the test kit of Ceyx, with
another frame, theme and origin than the mini-host. Mounting in a running Ceyx also needs its
version 0.17.0 and the check of its signed statement, which come with server mode.

- Kind: behavior
- Verify: test `mg_req_1402_pieces_mount_in_reference_host`
- Depends: MG-REQ-1439, MG-REQ-1440, MG-REQ-1441
- Decision: 0144, 0147

### MG-REQ-1403 · Isolated, validated, lazy pieces

Each piece MUST run isolated in a sandboxed frame (MG-REQ-1456), validate every message against
its schema (MG-REQ-1441), load lazily, declare its required
permissions and the minimum host version (MG-REQ-1440), and meet the budgets of MG-REQ-1438.4.

- Kind: behavior
- Verify: test `mg_req_1403_piece_isolation_and_budgets`

### MG-REQ-1404 · What cannot be seen does not appear

The UI MUST NOT show objects, links or counts the user is not authorized for; every link is
re-authorized at its destination; Menura's compiled SQL is never shown to end users; `pii`
columns are masked unless explicitly permitted. The server decides, never the page: what the
user may not see is in no response, and a request for it answers as for a name that does not
exist. Standalone, where everyone may see everything (MG-REQ-1410.2), a `pii` column is shown as
the project publishes it, and a value held in raw is masked.

- Kind: behavior
- Verify: test `mg_req_1404_unauthorized_objects_absent`

### MG-REQ-1405 · Actions go through the runtime

Every UI action that changes something MUST go through the same runtime as the CLI, with
confirmation, an idempotency key and audit, and MUST show its equivalent CLI command, ready to
copy, before and after it is done. The command shown, run in a terminal, gives the same result.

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
- Phase: 0.11
- Depends: MG-REQ-1402, MG-REQ-1406
- Decision: 0008

### MG-REQ-1408 · Transformations written step by step

In the UI the user of a `.sql` model MUST write only the transformation of each step, never
a file or the code around a step; Mergus writes and maintains that code. A `.py` model is
shown as its steps and edited as its code:

1. MG-REQ-1408.1: a `.sql` model is shown as its ordered steps, each with its
   transformation in DuckDB SQL; the user adds, edits, reorders and deletes steps, by
   writing SQL or with the quick actions of `ui/quick-actions.md`;
2. MG-REQ-1408.2: Mergus saves the model as the project file that `model/steps.md` defines,
   through the operations of MG-REQ-0377, and shows a file edited by hand as its steps
   again;
3. MG-REQ-1408.3: saving is an action of MG-REQ-1405: it goes through the runtime, is audited,
   and shows its equivalent CLI command;
4. MG-REQ-1408.4: the user picks the language when creating a model, DuckDB SQL by default,
   and a model keeps it. A `.py` model is shown as one code editor with the whole file, and
   beside it the list of its steps (MG-REQ-0612); the quick actions do not apply to it;
5. MG-REQ-1408.5: above each step the UI shows what it reads, each name with its columns
   and their types, and below it the name its result is saved under and the step that
   reads it. Both are labels, not part of the text. A new step opens with the template of
   MG-REQ-0377.2, and nothing in the text is locked;
6. MG-REQ-1408.6: each step of a model, in either language and whether the model is gold or
   intermediate, shows its result on all rows (MG-REQ-0680), read on demand as the user
   scrolls, never a sample. A step that fails shows its error in place, and the steps after
   it are shown as not computed;
7. MG-REQ-1408.7: deleting or moving a step, deleting every step and changing what the first
   step reads take effect after 5 seconds. Until then the step stays in place with a
   countdown and an undo action, nothing is written, and the UI names the steps and the
   models that read a column the change removes. After that, the editor's undo restores the
   steps while the model stays open;
8. MG-REQ-1408.8: when the user picks what a model reads, the UI lists the raw tables, seeds
   and models of the project, intermediate ones included and of either language, each with
   its columns and types and a way to open its full result (MG-REQ-1408.6).

- Kind: behavior
- Verify: test `mg_req_1408_steps_edited_in_the_ui`
- Phase: 0.11
- Decision: 0106, 0128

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
   link of MG-REQ-1431, or OIDC in the server mode of phase 1.4) may see and do everything. Restricting who sees or does what
   needs the host;
3. MG-REQ-1410.3: the UI, the CLI and the documentation say so where access is configured.

- Kind: behavior
- Verify: test `mg_req_1410_no_users_or_roles_in_mergus`
- Decision: 0082

