# Specifier playbook

How the specifier session works. It holds what a specifier session learned in the chat and
must not lose when it is cleared. Read it with `.claude/handoff.md` before anything else,
then read the neighbors as its section "How a session starts" says (MG-REQ-1751). Keep
it current. A rule the owner gives in the chat goes here in the same session, in a
specification pull request.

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

- Review with the `review-pr` skill, reading the diff yourself. No subagents for reviews or
  audits: they cost tokens.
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

Run the `close-phase` skill after the tag. The owner merges its pull request, then clears
the session. The next phase starts only in the session after the clear: the specifier of a
phase never files issues, specification changes or sessions for the next one.
