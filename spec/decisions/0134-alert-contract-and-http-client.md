# 0134 · The alert document, its ops rows and the HTTP client

- Status: accepted
- Date: 2026-12-16
- Context for: MG-REQ-1124, MG-REQ-1125, #746, #664. Completes decision 0105.

## Context
MG-REQ-1124 named the `mergus_alert` document's members but not their types. It said "one
`ops.alerts` row" per opened or resolved incident without mapping the columns. It did not
say who parses `[alerts]`. Mergus had a `Network` port but no real HTTP client.

## Decision
- `root` is an object with a `kind` and a `name`, so a receiver tells a model from a run
  without parsing text. `owner` is null, never absent, so every member is always present.
- One incident is one row in `ops.incidents` and one in `ops.alerts`, updated in place when
  it resolves. `recipients` says whether the incident's current event was delivered; an
  undelivered `opened` event of an open incident is sent again at the next check, so no column
  is added to `mergus_ops`, and adding `[alerts]` later never floods a receiver with old
  resolved incidents.
- The rows are written in the finalizer's transaction, not derived from the journal: an
  incident outlives the run that opened it and may be resolved by another one.
- `mergus-project` parses `[alerts]`; an invalid table is `MG-1109`. A webhook that cannot
  be used at send time is the warning `MG-1104`, because alerting never changes a run.
- The HTTP client is reqwest, blocking, with rustls on ring. It is maintained by the hyper
  team, it serves REST sources later (0.12), and it is wrapped behind the `Network` port
  (MG-REQ-0186). ring keeps the license list of `deny.toml` unchanged.

## Alternatives rejected
- `root` as plain text: a model and a run id would need guessing.
- Two `ops.alerts` rows per incident: the opened row would never show the resolution.
- ureq: one main maintainer (MG-REQ-0185).
- aws-lc-rs as the rustls provider: its OpenSSL license is not in `deny.toml`.

## Consequences
- #664 adds the real `Network` implementation with a timeout to `mergus-ports`, the
  `[alerts]` parsing to `mergus-project`, `schemas/mergus_alert/v1/` with examples
  (MG-REQ-0201), and the codes `MG-1104` to `MG-1109`.
