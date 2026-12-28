---
id: ui-host
title: Pieces, the contract of their host, design tokens and references
crate: none
phase: "0.10"
status: draft
depends_on: [ui-integration, ui-api]
---

# Pieces and their host

A piece is one HTML document with its files, which a host shows inside a sandboxed frame. It has no
network, no storage and no access to the page around it: it asks its host for everything by
messages. The contract of the host is Ceyx's, published in `eribertocz/ceyx` with schemas, examples
and a test kit (its `spec/contracts/host.md`, CON-20 to CON-25). Mergus follows it as it is and adds
nothing of its own, so the pieces the mini-host shows are, byte for byte, those Ceyx mounts.

```
 host page (mini-host, or Ceyx) ── MessageChannel ──▶ piece in a sandboxed frame
        │  start, route, theme, answer, part           │  ready, request, route, open, confirm
        ▼
 Mergus API (the mini-host calls it itself; Ceyx, from its server, with a signed statement)
```

| Piece | Kind | Shows |
|---|---|---|
| `home` (`heart-pulse`), `runs` (`chart-gantt`), `incidents` (`triangle-exclamation-point`), `settings` (`settings`) | `section` | One section each |
| `flow` (`workflow`) | `section` | The map and, as a second route, the page of a model, which only looks in 0.11 and edits from 0.12 |
| `data` (`table-2`), `connections` (`plug`), `models` (`boxes`) | `section` | The stored tables as a tree; the sources; the list of models |
| `add_data` (`file-up`) | `section` | From a file to a table (MG-REQ-1451) |
| `table_detail` | `side_panel` | One table: rows, contract, quality, versions |
| `changes` (`git-pull-request`), `environments` (`layers`), `trust` (`badge-check`) (phase 0.12) | `section` | What waits to be published; environments; the trust page |

The name in brackets is the Lucide icon of the section. Ceyx keeps `house` for its own Home.

### MG-REQ-1439 · One vocabulary of design tokens

A piece MUST ask only for the token names of `ceyx.design_tokens`, which the host sends in the
messages `start` and `theme` and the piece sets as CSS custom properties:

1. MG-REQ-1439.1: standalone, the mini-host sends the values of `mergus.design_tokens.json`, with
   the same names and structure and the four themes `light`, `dark`, `high-contrast-light` and
   `high-contrast-dark`. Its brand values (logo, `action`, typefaces of MG-REQ-1427) are
   Mergus's; its state colors (`positive`, `negative`, `warning`, `highlight`) and chart
   palettes are Ceyx's, so that a state looks the same alone and in the host.
2. MG-REQ-1439.2: the tokens document, the schemas `ceyx.ui_manifest`, `ceyx.ui_message`,
   `ceyx.search_entry` and `ceyx.error`, and their examples and test kit are copied, unchanged, in
   `ui/contracts/ceyx/`, with the commit of Ceyx they come from and the hash of each file. A
   check fails when a file differs from its hash, when a name used by a piece is missing in
   either tokens document, or when a state or chart value differs.
3. MG-REQ-1439.3: a check fails when the source of a piece has a color, a font family or a size
   in pixels outside the tokens file.
4. MG-REQ-1439.4: standalone, the user picks theme, density and language in the frame, which
   keeps them in the browser; the default follows the system. Inside another host they are the
   host's, and no piece offers them.
5. MG-REQ-1439.5: a piece links the style sheet `_host/fonts.css` of its host and uses the
   families that `start` names. The mini-host serves there the typefaces of MG-REQ-1427.

- Kind: behavior
- Verify: test `mg_req_1439_pieces_use_shared_token_names`
- Depends: MG-REQ-1402, MG-REQ-1427
- Decision: 0144, 0147

### MG-REQ-1480 · The values of the palette

`mergus.design_tokens.json` MUST give these values, approved by the owner on 2026-12-26. They are the
identity of Mergus on its own (`mergus ui`). Inside a host, as in the Ornis platform, every piece takes all
its colors from the host (MG-REQ-1439), and none of these values, nor the logo, is shown:

| Token | Light | Dark | Use |
|---|---|---|---|
| `action`, `focus` | `#007199` | `#10BFFF` | Cyan: main button, links, focus |
| `text-on-action` | `#FFFFFF` | `#04181F` | Text on it |
| `surface-dimmed`, `surface-sunken` | `#F7FBFC` | `#061015` | The ground of the page |
| `surface`, `surface-raised-1` | `#FFFFFF` | `#111E24` | Panels |
| `text` | `#111E24` | `#EFF4F7` | Main text |
| `text-dimmed`, `text-muted` | `#506169` | `#99A7AF` | Second text |
| `border`, `grid-line` | `#DCE4E9` | `#2A3B43` | Lines that only divide |
| `border-control` | `#72838C` | `#72838C` | Edge of a field or a quiet button |
| `bar-surface` | `#111E24` | `#111E24` | The navigation |
| `bar-text` | `#99A7AF` | `#99A7AF` | Its text |
| `bar-selected-surface` | `#2A3B43` | `#2A3B43` | The section chosen |
| `bar-selected-text` | `#FFFFFF` | `#FFFFFF` | Its text |

These belong to the frame of the mini-host alone, and no piece asks for them:

| Token | Light | Dark | Use |
|---|---|---|---|
| `action-hover` | `#025A7B` | `#75D1FF` | The main button under the pointer |
| `bar-selected-mark` | `#10BFFF` | `#10BFFF` | The mark of the section chosen |
| `logo-dots` | `#111E24` | `#EFF4F7` | The dots of the logo and its word |
| `logo-bar` | `#028CBC` | `#10BFFF` | The bar of the logo |

1. MG-REQ-1480.1: `#10BFFF` is only for dark grounds, since on white its contrast is 2.1, and `#028CBC` only for the
   logo. A value the tables do not give comes from the two scales of the decision 0183, never from another hue.
2. MG-REQ-1480.2: cyan is for the brand and for what a person does; it never means a state, and a chart does not
   take it from here. A state keeps the colors of MG-REQ-1439.1, with its icon and its word.
3. MG-REQ-1480.3: every other token of the document is derived from these, and so are the two themes of
   high contrast, where `action` and `focus` are `#025A7B` on a light ground and `#75D1FF` on a dark one. A check computes the contrast of WCAG 2.2 for each pair that is drawn together: at least 4.5
   for text and 3 for the edge of a control and the focus; in high contrast, 7 and 4.5.

- Kind: behavior
- Verify: test `mg_req_1480_palette_values_and_contrast`
- Depends: MG-REQ-1427, MG-REQ-1439
- Decision: 0177, 0183

### MG-REQ-1440 · The manifest of the pieces

From its first piece on, the build of `ui/` MUST write one `ceyx.ui_manifest` document of module `mergus`, and
`mergus ui --manifest --base <https address>` prints it with that address as `backend.base`:

1. MG-REQ-1440.1: it names, for each piece, its files with their SHA-256, its routes, its
   permission and its budgets, and the paths of the API it may ask for. A path of the API that no
   piece uses is not in it.
2. MG-REQ-1440.2: the permissions are four: `view` (everything that only reads), `operate`
   (run, backfill, stop, retry, publish a file), `change` (edit models, store a secret, decide on
   PII) and `promote` (promote and roll back). None includes another. Each has its title and
   description in every language. A piece declares `view`; it shows an action only when `start` names its permission, and the server
   checks it again (MG-REQ-1410.1).
3. MG-REQ-1440.3: a piece weighs at most 300 KB compressed with all its files and draws first
   within 1 second, the limits of Ceyx. The editor of a model is a route of `flow`, to which the
   `references` of a model lead. Its size with the map is measured in the build and written in the
   pull request that adds it.
4. MG-REQ-1440.4: the mini-host mounts its own pieces from this document only, and any other piece
   as MG-REQ-1407 says. The document passes the schema and the test kit of Ceyx.

- Kind: behavior
- Verify: test `mg_req_1440_pieces_described_by_manifest`
- Phase: 0.11
- Depends: MG-REQ-1407
- Decision: 0144, 0147, 0150

### MG-REQ-1441 · Messages between a piece and its host

A piece and its host MUST talk only with the messages of `ceyx.ui_message`, over the one
`MessageChannel` that the host opens after the frame loads:

1. MG-REQ-1441.1: the mini-host sends and accepts every kind of the closed list of CON-22.7, with
   the same limits and times, and passes the test kit of Ceyx on both sides.
2. MG-REQ-1441.2: when `theme` or `route` arrives, the piece follows without being mounted again.
3. MG-REQ-1441.3: a message that fails its schema is refused with `failed` and counted, never half
   applied. After 10 refusals in 60 seconds the piece is stopped.
4. MG-REQ-1441.4: a stable reference is a `ceyx.reference` of module `mergus`:
   `ornis:mergus/<kind>/<id>`, with the kinds `source`, `raw`, `model`, `gold`, `column`, `run`,
   `incident` and `environment`. The `id` is the stable identifier where Mergus has one
   (`mdl_…`, a run, an incident). Only where the name is the identity it is the name in UTF-8,
   in which every byte outside `A-Za-z0-9._-` is written `~` and two uppercase hexadecimal digits,
   so `~` is `~7E`; the dots of a name that is only `.` or `..` are written `~2E`. When that passes
   128 characters the `id` is `~sha256-` and the SHA-256 of the name in lowercase hexadecimal, which
   the server resolves among the objects the user may see. A reference is the same in links,
   messages, badges and the API.
5. MG-REQ-1441.5: a piece that fails or is not `ready` within 5 seconds shows its error in its own
   place, with a button to load it again, and leaves the rest of the page working.

- Kind: behavior
- Verify: test `mg_req_1441_piece_messages_validated`
- Depends: MG-REQ-1403
- Decision: 0144, 0147, 0150

### MG-REQ-1456 · The mini-host isolates as Ceyx does

`mergus ui` MUST serve and show every piece, its own too, under the restrictions of CON-20.9 and
CON-20.10, so that what works alone works inside Ceyx:

1. MG-REQ-1456.1: the files of a piece are under `/pieces/<module>/<piece>/`, with exactly the
   headers of CON-20.9, that path as the mount address. The frame has the attribute
   `sandbox="allow-scripts"` and no `allow` permission.
2. MG-REQ-1456.2: these files hold no data and need no session. They are the only answers with
   `Access-Control-Allow-Origin: null`, and the only requests that the server takes with the
   origin `null`; under `/api` that origin gets 403 as any foreign one (MG-REQ-1431.3).
3. MG-REQ-1456.3: only the page of the mini-host holds the session. It makes each `request` of a
   piece, after checking it against `backend.paths` as CON-22.8 says, and adds the header of
   MG-REQ-1431.4.
4. MG-REQ-1456.4: a message is at most 256 KiB, counted as its JSON text. A stream is relayed in
   such parts and stops when the piece is hidden or closed. A piece has at most 8 requests open,
   its stream counted.

- Kind: behavior
- Verify: test `mg_req_1456_pieces_served_under_the_restrictions_of_ceyx`
- Depends: MG-REQ-1431, MG-REQ-1441
- Decision: 0147, 0150

### MG-REQ-1457 · A piece works with what a sandbox allows

A piece MUST do its work with the messages of its host alone:

1. MG-REQ-1457.1: the environment and the time shown are part of its `route` and are drawn and
   changed inside the piece, because `start` does not carry them. A route has at most 512
   characters and never a value of the data, a token or a secret. The mini-host keeps both when
   the person goes to another section.
2. MG-REQ-1457.2: it keeps nothing in the browser. What a person has not saved is lost only after
   the answer `leaving` with `unsaved` true and the question of the host.
3. MG-REQ-1457.3: "copy" selects the text and copies it with the person's own gesture; when the
   browser refuses, the text stays selected and the piece says which keys copy it.
4. MG-REQ-1457.4: a confirmation is a `confirm` of the host. Where MG-REQ-1307 asks for a typed
   word, the piece has the field, a `confirm` with `destructive` true follows, and the server checks
   the word, sent in the body and never in the address. The `confirm` proves nothing to the server.
5. MG-REQ-1457.5: choosing or dropping a file, saving a file and printing belong to the frame of the
   mini-host. Inside a host without them the piece says where to do it: a file is placed in
   `data/<source>/`, or added with `mergus add source`. It says it as text, without a link.
6. MG-REQ-1457.6: it uses no worker. A calculation over 50 ms is cut in parts, so that the page
   answers while it goes on.
7. MG-REQ-1457.7: a piece has one stream at most. It may end at any time: the piece opens it again
   with `after` (MG-REQ-1432.3) and loses no event, waiting 1 second at first and 30 at most.

- Kind: behavior
- Verify: test `mg_req_1457_pieces_work_inside_the_sandbox`
- Depends: MG-REQ-1432, MG-REQ-1441, MG-REQ-1456
- Decision: 0147, 0150
