# Hand-over

Where the specifier stopped (MG-REQ-1755). Rewritten whole at each release, in at most one
page. Read it with `AGENTS.md` and `.claude/lessons.md`. Rewritten on 2026-12-25, at the
release of 0.9.1.

## Released

- 0.9.1 (the release of phase 0.9, Write step by step): tag `v0.9.1` on `18500eee`, release pull request
  #922. Release run 51823530380 ended
  green on 2026-12-25: five programs built and `release-artifacts` passed.
- 0.9.0: tag only, without files: its release run failed and #920 fixed the workflow.

## Next version

- 0.10 (The UI: see and trust): implementation 2026-12-26 to 12-29, freeze and tag on
  2026-12-30. Then 0.11 on 2027-01-04 and 1.0 on 2027-01-29; the roadmap has the rest.
- **Step 1, asked by the owner: before any implementation, review the specification and the
  issues of 0.10** (#853 to #861, #876, #925 to #927), and correct what you find. Three issues came
  on 2026-12-25 from two audits (decision 0173): **confirm or move the date on the first day**, and say it on #783.
- Then #853, #855 and #925 in parallel; #926 next (already `owner-authorized`), before #854; the rest by "Depends on". #855 also adds the state fixture of
  0.9.1 (MG-REQ-1548). The issue of PyPI (MG-REQ-1632), filed once this hand-over is in `main`, needs the owner's label and goes after #857. #927 goes after #861;
  its first test is on macOS. 0.11 is #862 to #865 and #928.
- Prototype of the UI, for 0.10 and 0.11: https://claude.ai/artifact/UX28n9zaWBenUG9sbSALg4.
  The owner approved it on 2026-12-25 as the direction, with a condition that rules every UI
  issue: **show them each screen, one at a time, with real data and few words, and merge only after their
  yes; never overwhelm comes first** (MG-REQ-1464, decision 0171).

## Neighbors (read on 2026-12-25, Menura on 2026-12-24)

- Board: https://github.com/eribertocz/ornis/issues/28. Request issue: #783.
- Ornis 0.2.2 (tag). `release.yml` pins `ornis-delivery` 0.1.1: move the pin to 0.2.2 in 0.10
  (needs `owner-authorized`). Ornis 0.3.0 needs Mergus 0.9.0 (DEP-6).
- Menura 1.7.0; Mergus 0.10 moves its pin from 1.3.0 to it (#926). Ceyx 0.3.0; nothing needed before Ceyx 0.16.0.

## Open items

- Spec-defects: #504 (`--no-extract`), #496 (maintenance: write its rules for 0.12), #453
  (suite run twice). None blocks 0.10.
- Needs-owner, old: #136, #140, #123; #773 (in 0.10 now), #774 (first wave in 0.13; its text
  says 0.12). #71 and #237 are old records. #906: answered, planned by decision 0168.
- Small work for 0.10, to join to issues of its area: compile the fuzz targets and the musl
  targets in each pull request; `parse_date` accepts 31 February; `--in-diff` fails on a deleted
  line that starts with `--`; `xtask` and `mergus-runtime` are near 10,000 lines; a test of
  MG-REQ-0641 writes in the crate folder; Windows CI is near its 40 minutes.

## Requests

- To Ceyx: owed the result of the Firefox and WebKit trial (0.10) and the compressed size of the
  map with the editor (0.11). Nothing open with Ornis (#783).

## Owner decisions (2026-12-24 and 25)

- One session per medium or large job, closed at its end; subagents only for short reading.
- A request of another module is accepted when it is good for the platform, not only for us.
- The UI: decision 0171. The rules are written and the issues follow them. Review #862 (presets) now that the
  quick actions are gone.
- `uvx mergus ui` from PyPI in 0.10 (decision 0172).
- Windows programs are to be signed for free, as Ornis plans. SignPath Foundation is the
  candidate: prepare the "Code signing policy" of the README and give the owner the form to
  send. It may refuse. No version waits for it.
- Adding data asks nothing, saving is not publishing, the tree of the editor only helps to write the open
  model, tables are managed in Data (MG-REQ-1451, MG-REQ-1473, MG-REQ-1408), and only publishing speaks of
  an environment (MG-REQ-1474, decision 0174: add it to #861 and #863).

## Decisions pending

- Requests to Ornis and Nucifraga from the audits are written and not sent: they wait for the owner's word.
- **Proposal, not approved: draft, in review, published** instead of dev and prod for the user; the
  owner decides before 0.11 starts. Draft: its author only. In review: a fixed numbered copy seen by
  the role Reviewer. Published: exactly what was approved. With Git, the review is the Git one
  (MG-REQ-0191, 1225). Whether `dev-*` stays is decided in 0.12 with tests. It needs Accipiter to
  read unpublished data, not asked yet. Write no rule and send no request before the owner's yes.
- **Proposal, not approved, for Ceyx before its 0.10**: who sees which rows is set on one screen, group to
  values picked from lists, and Ceyx writes the Menura policy. Nothing for Mergus (MG-REQ-1015); not sent.
- Lines or bands between the layers of the map: show both with the real map (#859).
- The specifier recommended a "No binaries for 0.8.0" note on that release; not confirmed.
- Four corrections of the instruction files found by an audit wait for the owner's yes.

## To verify

- An installed 0.9.1 archive on macOS and Windows: only the workflow's smoke test ran there.
