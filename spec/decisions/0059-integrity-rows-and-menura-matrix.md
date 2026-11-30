# 0059 · Integrity check rows before the ops zone, and the second Menura version of the CI matrix

- Status: accepted
- Date: 2026-11-29
- Amends: 0057 (Menura, D1), 0058
- Context for: phase 0.5 (`contracts/menura-inputs.md`, `contracts/menura-catalog.md`)

## Context
Two spec defects found while planning phase 0.5:

- MG-REQ-0234 stores the rows a failed integrity check returns "up to a configurable limit",
  but names neither the store nor the configuration key. The ops zone, and the failing-row
  sample of MG-REQ-0815 with its limit, come in phase 0.7 (decision 0057).
- MG-REQ-0217.2 runs the CI matrix against the pin and the newest newer 1.x release, but
  MG-REQ-0299.2 vendors only the pin's schemas, and nothing said how CI finds that release.

## Decision
1. **Integrity rows (MG-REQ-0234.2).** In phase 0.5 Mergus keeps no returned row and reports no
   row value: rows can hold `pii` values, and the log API carries metadata only
   (MG-REQ-1103). Only the number of returned rows is reported, as `failing_rows` of the
   check's `quality_result` event. No configuration key is added: the `[limits]` table of
   `project.toml` holds run limits (MG-REQ-0718), not diagnosis settings. From phase 0.7 the
   rows are stored like the sample of MG-REQ-0815, in the ops zone, with its limit and default
   and with `pii` columns pseudonymized, so one key serves tests and integrity checks.
2. **Matrix version (MG-REQ-0217.3).** The second version is a fixed value,
   `MENURA_NEXT_VERSION` in `.github/workflows/ci.yml`, not a network lookup, so a CI run is
   deterministic. It changes by a specification change and an owner pull request, since
   workflows are owner files (MG-REQ-1723). It is empty while 1.2.0 is the newest 1.x release.
   The job installs it from source with its own tag, as for the pin; nothing of it is
   vendored, and every document is still validated against the pin's schemas. Major version 1
   is compatible, so the job only proves that the newer Menura accepts what Mergus emits and
   that Mergus accepts what it prints.

## Consequences
- An implementer of MG-REQ-0234 writes no row store and no configuration key in phase 0.5.
- Adding a newer Menura release to CI needs no new vendored directory, and moving the pin
  remains the only change that replaces `vendor/menura/<version>/`.
