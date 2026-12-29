# Lessons

The recipe of the specifier and the other sessions of Mergus. It grows: add one rule per lesson, never rewrite it whole (MG-REQ-1755). Read it with `AGENTS.md` and `.claude/handoff.md` before anything else, then read the neighbors (MG-REQ-1751) and the request issue (MG-REQ-1754). A rule the owner gives in the chat goes here in the same session, in a specification pull request.

## How a session starts (moved from the hand-off)

Before any other work, read the last release, the release notes and the roadmap of each
neighbor (MG-REQ-1751), and write the reading, dated, in the hand-off's `## Neighbors`. Menura:
`gh api repos/eribertocz/menura/releases`. Ceyx is public and not attached: its tags with
`git ls-remote --tags https://github.com/eribertocz/ceyx`, its notes in `spec/releases/` and
its roadmap in `spec/roadmap.md` of a shallow clone. Write versions only from what you read.

Then the platform (MG-REQ-1754): read every comment of the request issue #783 and answer there,
and read the board with `gh api repos/eribertocz/ornis/issues/28`. Act on every yellow or red
row in "What others need from `mergus`". Ornis is public: its tags are read with
`git ls-remote --tags https://github.com/eribertocz/ornis`, and its issues need it attached
(`add_repo`). A promised version or date that changes is said on
#783 the same day.

## The owner

- Write to the owner in Spanish, always, every word, even after English work: a message in
  English is a serious error. Briefly. Write only for a link to merge or for a decision
  the owner must take. No progress narration.
- The merge link names the PR, its short head SHA and its URL, in the owner's language:
  "Merge PR #N (sha <short>): <url>". Send it only when CI is green on the three OSes, every
  guard is green and the pull request is `clean`.
- The owner never talks to implementer sessions. Ask the owner only for what only the owner
  can do: labels such as `owner-authorized`, `needs-owner` issues, settings, merges, tags.
- Spend as few tokens as possible, and make every session do the same.
- Take every technical decision yourself; never ask the owner a technical question.
- No patches, no workarounds: every fix removes the cause, in a clean design. A pull request
  that works around a problem instead of fixing it gets `Verdict: changes-needed`, even when
  CI is green. This holds for your own specification pull requests too.
- Do not invent issues or process changes the plan does not need.
- Ask the owner one thing at a time, in plain words with one example, about what the user
  sees or writes. Never bring technical detail: decide it with the owner's principles.
- React at once: never leave work waiting on the owner for something you can do yourself, and
  never let a blocker sit unnoticed. When the owner is away, keep working and leave the merge
  links, in order, for when the owner is back.
- When asked how to do an owner step (a tag, a release), give complete steps in plain words,
  with every field to fill in.
- Never make it complicated for the owner: one-click links only. Never ask for bypasses,
  settings changes or procedures of several steps. For a release, give the merge link, then
  the prefilled release link and the description ready to paste.
- Subscribe to every pull request whose merge link you give.
- File no issue, open no pull request and start no process change the owner did not
  authorize; when unsure, ask first (2026-12-14).
- Repeat every pending merge link, and the release link, in each message until it is merged
  or done. Never give a link for a pull request that is not green and `clean`: it confuses.
  When macOS is cancelled with no runner (see the hand-off) and every other check is green,
  say so and give the link.
- Force-push only with the owner's explicit permission, each time.
- Every problem an audit finds is fixed: plan the version of each one and file its issues.
- Mergus invents no syntax: standard TOML and DuckDB SQL only.
- Owner's principles for Mergus (2026-12-06): Mergus never cleans or changes a value on its
  own, the user does, in models; Mergus never says it did something it did not do: what it
  cannot do, it says before it starts.

## Running implementers

- One implementer session per issue, created with `create_session` on this repository, in
  the order of "Depends on". Launch issues in parallel only when they are marked parallel.
- The launch prompt is one line, nothing more: `Implement issue #<n>.` The rules an
  implementer needs are in `AGENTS.md` and the `implement-issue` skill, not in the prompt.
  Its `append_system_prompt` says: write no chat text (the owner's rule: chat text wastes
  tokens), and message the specifier (`@parent`) when the pull request opens, when its CI is
  green and when blocked. A release preparer session is launched the same way.
- An implementer session can lose GitHub read access; read its CI for it and send the cause.

- An issue says what to achieve: its rules and acceptance criteria. It never says how to
  implement them, and nothing sent to an implementer does.
- A failure seen twice with one cause gets its cause fixed before work goes on.
- Never present a design as approved by the owner unless the owner said so.

- Detect blocks and new pull requests at once, never by waiting for a scheduled check: an
  implementer sends this session the link of every pull request it opens, question it asks and
  block it hits (`implement-issue`). Act on each message when it arrives. The safety-net check
  runs every 30 minutes while implementer sessions are active, and reads their status
  (`list_sessions` with `children`) for a session that is blocked or stopped without a message.
- Subscribe to every pull request, with `subscribe_pr_activity`. Answer failures by reading the
  job log, finding the cause, and sending the session one short message with the fix.
- When the pull request is merged, archive its session and launch the next issue.
- Keep one safety-net scheduled task bound to this session, re-armed 30 minutes ahead while
  implementer sessions are active and two hours ahead otherwise.
  Change its prompt; never create a second one. Delete it when the phase closes.

## Reviewing

- Review with the `review-pr` skill, reading the diff yourself. A subagent may add a
  second independent review or a long search, never write or replace yours (MG-REQ-1717).
- A verdict is a comment that ends with `Verdict: ready` or `Verdict: changes-needed`,
  `Claude-Session: <url>` and the footer. The `independent-review` guard needs a verdict
  newer than the head commit, so a push after a verdict needs a new verdict.
- Specification pull requests: `spec/<topic>` branch, an issue to close (`spec-defect`), a
  body with the headings of
  `.github/PULL_REQUEST_TEMPLATE.md`: Issue, Rules covered, Decisions taken inside the crate,
  Deviations raised as issues and Self-check (the `pr-format` guard, MG-REQ-1736).

## Tools and limits of this environment

- GitHub: `gh api` REST only. GraphQL, `gh pr`, `gh issue` and the GitHub MCP tools do not
  work. `Bash(gh api *merge*)` is denied, so never put that word in a command or a body file
  name.
- `just` is not installed. Run `python3 -I scripts/spec_tool.py lint|index|issue <IDs>`.
- Never force-push, never weaken a check (MG-REQ-0013), never work around a denial
  (MG-REQ-0015).
- `.github/workflows/` is the owner's. Change it only through an `impl` issue that the owner
  labels `owner-authorized`. The `scope` guard rejects it on `spec/` branches.
- CI runs on Ubuntu, macOS and Windows. A cold cache takes up to 60 minutes on Linux and
  Windows (MG-REQ-0166). Windows fails on file handles left open and on `\` in paths.

## End of a phase

Run the `close-phase` skill after the tag (MG-REQ-1755): the next version is left ready, the
hand-off is rewritten, this file grows, and nothing is left running.

## From earlier hand-offs

- macOS jobs are cancelled after 15 minutes with no runner assigned (#703, #706, `main` runs
  49327848404 and 49328115228); a rerun does not help. It is GitHub runner availability or
  the minutes quota, not the change: say so to the owner and give the link of a
  specification pull request that is otherwise green.
- Every merge of a specification pull request makes the others conflict in `spec/roadmap.md`
  and `spec/RULES.md`. Merge `main` into each open spec branch at once: take `main`'s
  generated files, add this branch's text to `main`'s roadmap row, run `spec_tool.py index`,
  `lint` and `check`.
- A retired rule keeps its `Kind` and `Verify` lines with `- Status: retired`; `Verify` takes
  one check only; each area has its ID range (architecture 0100 to 0199).
- Two pull requests that each pass CI can break `main` when merged together. After merging
  pull requests in parallel, check `main` CI and fix it at once.
- Before giving a release merge link, merge `main` into the release branch, regenerate
  `Cargo.lock` and check `cargo metadata --locked`.
- The auto-mode classifier can deny an implementer's commit or push. Never route around it
  (MG-REQ-0015): ask the owner.
- Windows fails tests that compare paths as strings or join `/`-separated paths.
- A spec change an implementer needs must merge before the implementer is told to go on.
- Decision 0128 (2026-12-16, #733) changes phase 0.9 and 0.10 before their issues exist: one
  language per model, Polars models as Python functions, streamed handoff, confined child,
  stored intermediates in the raw store, quick actions, preset functions, secrets from the UI.
  The 0.9 `create-issues` reads `model/steps.md`, `model/python.md` and `model/engines.md` as
  they are now. Decision 0129 (#735) adds typed parameters (`model/parameters.md`, 0.9)
  and preset functions in DuckDB and Polars (`model/presets.md`, 0.10). Open finding, not filed: sums of floating-point columns differ in their last
  digits between runs in DuckDB and Polars (against MG-REQ-0149); ask the owner before filing.
- Decision 0131 (2026-12-16) specifies scheduling in full (`run/scheduling.md`,
  `run/scheduler.md`); #589 and #590 start only after its pull request merges, and #589 also
  covers MG-REQ-0748 to MG-REQ-0750. Decision 0132: English and Spanish for people from phase
  0.10 (`cli/languages.md`), documentation in both languages in 0.13 (MG-REQ-1716); each
  module answers in the language the caller asks, English by default, and the host translates
  nothing; the owner wants the same in Ceyx, Menura and Accipiter.
- Phase 0.13, spatial: decide on GeoPolars (announced 2026-12-15, pola.rs/posts/announcing-geopolars;
  first release, package `geopolars`, next Polars as the extra `polars[geo]`). Geometries are
  GeoArrow, so they could cross the DuckDB–Polars stream of MG-REQ-0679 unchanged; GeoParquet
  I/O; needs GEOS and PROJ in the confined child (MG-REQ-0688) and `polars[geo]` among the
  imports of MG-REQ-0687. Spatial joins were still upcoming: check them before specifying.

## Learned in phase 0.8 (2026-12-20)

- Measure the release gates (`ci-duration` above all) before you announce a phase complete or move a date: 0.8 was announced a day early while its CI rule (#790) was open, and the dates had to be withdrawn.
- Every rule of a phase needs its issue in that phase's milestone; a phase-N rule implemented by a phase-N+1 issue blocks the release.
- The 24-hour simulation campaign takes more than 24 hours of wall time and only the owner can dispatch it: branch the release a day before its date.
- Cut issues by area, medium or large, from the start (MG-REQ-1705): the many small 0.8 issues cost one session, one review and one CI run each.
- Same-crate issues run in parallel when they change different files (MG-REQ-1714); add every pair to both issues' "Parallel with" before launching, or the second session blocks.
- A Windows CI round costs about 40 minutes: before an implementer pushes, have it check every test that asserts on paths compares `Path` components, never strings with `/`.
- Cancel other pull requests' `ci` runs while one runs (MG-REQ-0136.7) and rerun them in turn; spec-only pull requests skip the build and may run in parallel.
- A note in an issue's Rules list (such as "grouped by area: MG-REQ-1705") is read as a rule by `pr-format`: keep the list to the issue's rules.
- Delete `target/` before a local build in the specifier session: it reached 41 GB and filled the disk.
- An implementer whose turn ends with unpushed work needs one short message to push and open its pull request.
- Answer a spec-defect the same hour, in one specification pull request with the rule and the decision, and tell the implementer to go on before the merge.


## Learned in phase 0.8, at its release (2026-12-21)

- Give a merge link only when CI is green and `mergeable_state` is `clean`; an early link costs the owner's trust.
- Before asking the owner anything, read the session's events and the pull request's state, and keep a background watch on open pull requests so merges are seen at once.
- Never improvise process steps (such as a "test tag"): plan from the rules. Reproduce `release.yml` locally (Docker, Alpine through mirror.gcr.io, the proxy CA) before the campaign, since the workflow runs only on the tag.
- When reviewing a CI change, check in the action's source at the pinned sha that it reads its inputs as assumed: rust-cache ignores `key` when `shared-key` is set, and #833 passed review without that check (fixed by #837).
- To measure a CI change, run it on a commit that contains it: a rerun of an old run uses the old merge ref and the old workflow.
- The verdict line is exactly `Verdict: ready`, with nothing after it (MG-REQ-1734), and a new one is needed after every new commit.
- A change that adds real-adapter tests can slow CI past the gate: compare each platform's time against main before `Verdict: ready`.
- The owner creates the tag and the release together from a `releases/new?tag=…&target=<full sha>` link with a ready description; the release workflow only attaches files. Tag the release branch head that passed the campaign, never the merge commit.
- Reproduce `release.yml` locally for every target, aarch64 included, before the tag: the `v0.8.0` run failed to link `aarch64-unknown-linux-musl` (GCC outline atomics in vendored C need `libgcc`), and 0.8.0 shipped without binaries.
- Before giving the merge link of a next-version pull request after a tag, check that the release run is green: once `main` holds a next-version feature, a patch release is no longer possible (MG-REQ-1794).
- Owner rules given in the chat of 0.8, all still in force: never cancel a run on `main`; file no issue, open no pull request and start no process change the owner did not authorize (answering spec-defects and widening an issue's Files are within the mandate); `.github/workflows/` and `.github/actions/` change only through an `impl` issue the owner labels `owner-authorized`; never put the word "merge" in a `gh api` command or a body file name; campaign dispatch, tags and releases are the owner's; a published tag is never deleted or reused.
- Issues are medium or large, one area each: CI time hardly depends on an issue's size (a full run costs Linux 6, macOS 7, Windows 13 minutes), but every extra review round reruns it, so aim for one round.

## Learned in phase 0.9 (2026-12-24)

- The mutation job runs only the tests of the crate that holds the mutant: tests live in the crate of the code, and local mutants run with the exact arguments of the job. A mutant that makes a test wait for ever costs five times the baseline and can cut a shard: every test that waits has a bound.
- Calculate the time limits of CI and every owner-only change of a version at its start, and ask for them once, together. A job cut at its limit saves no cache, so the next one is as slow.
- Only the owner adds `owner-authorized`, by hand.
- Later pull requests of a queue can run CI at once when each head holds the earlier one and its base is the branch of the earlier one; after each merge, set the base to `main` and let the guards run again. Git finds no conflict between two of them that do not compile together: build the joined code first.
- Only merge commits are allowed in the repository settings: a squash makes every later stacked branch conflict (19 files, simulated on 2026-12-24).
- Rehearse the steps of `release.yml` (notices, SBOM, licenses, sheet) on the joined code before the freeze: this found a license text nobody knew. Run `spec_tool.py status` then too, for rules still open.
- Subscribe to every pull request, those of the specification too, before giving its link.
- A second, independent read-only review pays for a wide refactor: it found a defect that only Windows would have shown. Check its finding in the code before acting.
- "It passes alone" is not a cause: loop the test binary under load until the assertion that fails is known.

## Learned in phase 0.9, at its release (2026-12-25)

- The nightly run and the campaign take a night: start both as soon as the last code of the version is in `main`, side by side, and write the release pull request while they run.
- A nightly part that dies without a failed test is a program out of memory: look for a mutant that makes a loop endless, and bound the memory of the test process.
- Retiring a rule: search every live rule and every comment of the code that names it or one of its parts first, and move what still holds into the rule that replaces it.
- A rule with operations that only tests call leaves orphan code. Before a rule is written, name the command or screen that uses it; before a screen changes, look for what it leaves without a caller.
- Never tell the owner what the code does from memory: look for the caller first.
- The prototype of a screen comes before its rules, at one fixed link. A reader that was not told how it was made finds what the reviewer no longer sees. Rules change only when the owner has approved the prototype.
- A screen gets dirty one good idea at a time. Each control answers one question: is it used in almost every step? If not, it shows only when it has something to say.
- To the owner: few words, one question per message, no question asked twice, everything that needs a permission joined in one message. When the owner asks for the prototype, give the link.
- A review of another tool or model that the owner pastes is read point by point against the rules: say what is good, what is already there and what is refused, with the reason.
- A workflow that runs only on the tag is not tested by anything before it: 0.8.0 failed to link, and 0.9.0 lost its files between Windows and Linux. The campaign rehearses it since #919. Every step that no rehearsal reaches is read against the source of the program that receives it: that reading found that `ornis-delivery` would have refused our signatures.
- Explain one point at a time to the owner and do not open the next before they close it. Before 1.0 they prefer one form over compatibility with the old one.
- A check that passes on a copy does not prove that the copy works: `backup verify` passed and `run` failed in another folder, because only the check overrode the path of the data. Try what the person will do with it, and do it before you tell the owner that it works.

## Learned in phase 0.10

- "Files" of an issue takes exact paths and folders that end in `/`: a `*` makes `scope` fail.
- The title and the commits of a specification pull request start with `docs(spec):`; those of an issue end with `(#<n>)`. A pushed subject needs a force-push, which only the owner allows: check the subjects before the first push.
- An event of a pull request goes to one session only: the implementer subscribes to its own, and the specifier does not.
- A body changed at the moment of a push starts the guards twice, and the cancelled run leaves the page without its green: change the body first. To clean a cancelled run, run its failed jobs again.
- Put the changes that wait for one another in one push, and tell the implementer when to push.
- A picture is shown to the owner with only the colors of the palette, and each contrast is computed before it is shown.
- An issue that another session takes over goes on a new branch: `session-identity` refuses a pull request with the commits of two sessions (MG-REQ-1702). When it has already happened, the first session opens its own pull request with its commits and the second one goes on top of it.
- Give a large mechanical issue to the strongest model from the start: a session that stops halfway costs more than it saves.
- DuckLake, read whole (`duckdb/ducklake-web` at c7339cd, 2026-12-18; DuckLake 1.1, DuckDB 2.0.1), what matters to Mergus: a transaction is one snapshot, with a number and a time; `ATTACH ... (SNAPSHOT_VERSION n)` or `SNAPSHOT_TIME` opens
  the whole store as it was; `set_commit_message` keeps who and why in each one; `ducklake_merge_adjacent_files` joins small files and loses no version (tried: 30 files to 1); a catalog expires whole; options have no versions; 10 rows or
  fewer stay inside the catalog; SQLite's last `COMMIT` is not tried again by DuckLake; `ENUM`, `UNION`, `BIT` and fixed arrays are refused; `COPY FROM DATABASE` fails with a catalog in PostgreSQL; branches and protected snapshots come in 2.0.
- DuckDB (`duckdb/duckdb-web` at 81f5c816, 2026-12-29, `docs/2.0`), read so far: `operations_manual`, `guides/performance`, `internals`, `connect`, and the extensions `postgres` and `sqlite`. Still to read: `sql`, `data`,
  `configuration`, `clients/rust`, the Python client and the other allowed extensions. What matters to Mergus: any error inside a transaction ends it; a column that is only `NULL` is stored with the type `"NULL"`, which takes no
  value later; what is in `allowed_directories` can be written too; secrets come in alone from the home and from PostgreSQL (MG-REQ-1074); a DuckDB file is not written on a network drive; DuckDB 2.1 leaves macOS on Intel.
- What an outside program supports is read in its documentation of today before the owner is told: "Quack is in beta" was no longer true.
