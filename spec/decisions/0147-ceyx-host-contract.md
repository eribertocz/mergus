# 0147 · Mergus follows the host contract that Ceyx publishes

- Status: accepted
- Date: 2026-12-22
- Amends: 0144

## Context

Decision 0144 said that Ceyx had not published the contract of its pieces, and gave Mergus its own
manifest and messages. That was wrong. Commit `0dd8a8e` of `eribertocz/ceyx` has `ceyx.ui_manifest`,
`ceyx.ui_message`, `ceyx.search_entry` and the design tokens, with schemas, examples and a test kit.
Its rules refuse what 0144 planned: a Web Component in the host's page (CON-20.2), a piece with
network or workers (CON-20.8, CON-20.9), more than 300 KB per piece, and binary answers. Ceyx plans
to mount pieces in its 0.17.0 (2027-03-04, an estimate).

A trial on 2026-12-22 ran Lit and CodeMirror 6 in Chromium inside a frame with the headers and the
sandbox of Ceyx: both drew with their styles, browser storage was blocked, and copying with the
person's gesture worked. The nightly run repeats it in Firefox and WebKit (MG-REQ-1438.2).

## Decision

- The mini-host implements Ceyx's contracts, copied with their commit and hashes, and shows its own
  pieces under the same restrictions (MG-REQ-1456, MG-REQ-1457). There is no contract of Mergus's own
  and no second way to mount.
- CodeMirror 6 replaces Monaco, and rows are typed JSON instead of Arrow.
- The other libraries follow Ceyx where it has chosen: Lucide, Fontsource, ESLint, Prettier and
  TanStack Virtual. OFL-1.1 is allowed for typefaces only (the owner approved it on 2026-12-22).
- Lit stays: modules never share code, so Ceyx's Svelte would bring nothing.

## Consequences

- Inside Ceyx some actions belong to the frame of the mini-host alone: choosing a file, saving one,
  printing, theme and language.
- Mergus checks the signed statement of Ceyx (CON-22.11) from phase 1.1, moved forward from 1.4 by
  the owner on 2026-12-22 so that it is ready before Ceyx 0.17.0; until then its
  pieces are proven with the test kit and a reference host.
- A new major version of Ceyx's contracts needs a decision here (0150 amends this).
