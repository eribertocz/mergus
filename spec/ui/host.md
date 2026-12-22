---
id: ui-host
title: Design tokens, the manifest of a piece and its messages
crate: none
phase: "0.10"
status: draft
depends_on: [ui-integration]
---

# Pieces and their host

A piece is one Web Component that a host mounts. The Mergus mini-host mounts the same pieces a
host of the ecosystem would. Ceyx is the first host outside Mergus, from its 0.16.0; until it
publishes the contract of its pieces, the documents of this file are Mergus's side of it, at
version 0.x, and mounting in Ceyx is not promised by phase 0.10.

| Piece | Shows |
|---|---|
| `mergus-home`, `mergus-map`, `mergus-runs`, `mergus-environments`, `mergus-incidents`, `mergus-settings` | One section each |
| `mergus-model-editor` | One model, step by step |
| `mergus-table` | One table: rows, contract, quality, versions |
| `mergus-trust` | The trust page of one area |

### MG-REQ-1439 · One vocabulary of design tokens

A piece MUST ask only for the token names of the Ceyx design tokens document
(`ceyx.design_tokens.json`, W3C format), as CSS custom properties:

1. MG-REQ-1439.1: standalone, the mini-host serves `mergus.design_tokens.json`, with the same
   names and structure and the four themes `light`, `dark`, `high-contrast-light` and
   `high-contrast-dark`. Its brand values (logo, `action`, typefaces of MG-REQ-1427) are
   Mergus's; its state colors (`positive`, `negative`, `warning`, `highlight`) and chart
   palettes are Ceyx's, so that a state looks the same alone and in the host.
2. MG-REQ-1439.2: the Ceyx document is copied in the repository with its version and hash. A
   check fails when a name used by a piece is missing in either document, or when a state or
   chart value differs.
3. MG-REQ-1439.3: a check fails when the source of a piece has a color, a font family or a size
   in pixels outside the tokens file.
4. MG-REQ-1439.4: the user picks the theme in Settings; the default follows the system.

- Kind: behavior
- Verify: test `mg_req_1439_pieces_use_shared_token_names`
- Depends: MG-REQ-1402, MG-REQ-1427
- Decision: 0144

### MG-REQ-1440 · The manifest of the pieces

`mergus ui --manifest` MUST print the document `mergus_ui_manifest`
(`schemas/mergus_ui_manifest/v0/`) with, for each piece: its element name, the file that defines
it with its `sha384` integrity hash and size, the oldest host contract it works with, the
permissions it needs, the attributes it takes and the messages it sends and accepts. The
mini-host mounts its own pieces from this document only, and any other piece as MG-REQ-1407
says.

- Kind: behavior
- Verify: test `mg_req_1440_pieces_described_by_manifest`
- Depends: MG-REQ-1407
- Decision: 0144

### MG-REQ-1441 · Messages between a piece and its host

A piece and its host MUST talk only with the messages of `schemas/mergus_ui_message/v0/`, as
DOM events for a Web Component and `postMessage` for an iframe:

1. MG-REQ-1441.1: the host gives `context`: language, theme, environment, time shown
   (MG-REQ-1422), user, permissions, and the address of the API. It sends it again when any of
   them changes, and the piece follows without being mounted again;
2. MG-REQ-1441.2: the piece sends `ready`, `navigate` (a stable reference and a section),
   `title`, `notify` and `error`. It never changes the address of the page or opens a window;
3. MG-REQ-1441.3: a message that fails its schema, or whose origin is not the declared one, is
   dropped and counted, never half applied;
4. MG-REQ-1441.4: a stable reference is `<kind>:<name>`, with the kinds `source`, `raw`,
   `model`, `gold`, `column`, `run`, `incident` and `environment`; a name is the one the
   project uses. It is the same in links, messages, badges and the API;
5. MG-REQ-1441.5: a piece that fails shows its error in its own place, with a button to load it
   again, and leaves the rest of the page working.

- Kind: behavior
- Verify: test `mg_req_1441_piece_messages_validated`
- Depends: MG-REQ-1403
- Decision: 0144
