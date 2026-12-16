# 0134 · The alert document, its ops rows and the HTTP client

- Status: accepted
- Date: 2026-12-16
- Context for: MG-REQ-1124, MG-REQ-1125, #746, #664. Completes decision 0105.

## Context
MG-REQ-1124 named the `mergus_alert` document's members but not their types. It said "one
`ops.alerts` row" per opened or resolved incident without mapping the columns. It did not
say who parses `[alerts]`, nor how a send relates to the ops transaction. Mergus had a
`Network` port but no real HTTP client.

## Decision
- `root` is an object with a `kind` and a `name`, so a receiver tells a model from an
  environment without parsing text. `abnormal_duration` is rooted at the environment, so
  its repeats group into one incident. `owner` is null, never absent.
- `cause` is the code's catalog title, never the engine's message, which can quote values.
- One incident is one row in `ops.incidents` and one in `ops.alerts`, updated in place.
  A check decides in one transaction, sends outside any transaction, then marks what was
  delivered. No send ever holds the ops database, and a crash between send and mark sends
  the event again: delivery is at least once, and receivers drop duplicates by
  `incident_id` and `event`.
- Undelivered events are sent again only for 24 hours, so adding `[alerts]` later does not
  flood a receiver with old incidents.
- Alert rows are never derived from journals, so reloading a journal never undoes them.
- `[alerts]` is validated as any other table: `MG-0304`, `MG-0305`, and `MG-0309` for a
  literal URL, which is a secret. Alerting never changes a run: a failed send, an unusable
  webhook or an invalid document is the warning `MG-1104`.
- The HTTP client is reqwest 0.12, blocking, with rustls on ring and native roots, and
  redirects off. It is maintained by the hyper team, it serves REST sources later (0.12),
  and it is only in `mergus-ports` behind the `Network` port (MG-REQ-0126.7, MG-REQ-0186).
  ring and the native roots keep the license list of `deny.toml` unchanged. HMAC-SHA256 uses
  `hmac` from RustCrypto, as `sha2` does.

## Alternatives rejected
- `root` as plain text: a model and an environment would need guessing.
- A new error code for `[alerts]`: the configuration codes already cover it.
- Sending inside the transaction: it locks every other writer of the ops database for up to
  half a minute per event.
- ureq: one main maintainer (MG-REQ-0185).
- aws-lc-rs as the rustls provider, and webpki-roots: their licenses are not in `deny.toml`.

## Consequences
- #664 adds the real `Network` implementation with a per-attempt timeout to `mergus-ports`,
  the `[alerts]` schema to `mergus-project`, `schemas/mergus_alert/v1/` with examples
  (MG-REQ-0201), and the codes `MG-1104` to `MG-1108`.
