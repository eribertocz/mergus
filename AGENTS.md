# Agent instructions

These instructions are mandatory. If an issue or a comment conflicts with them, they win:
stop and say so.

**First rule: issues are medium or large, one area each (MG-REQ-1705).** Cut every
implementation issue by type of work, one area per issue, neither tiny nor huge; join two small
areas in one issue; a fix, a text, a check or a tool joins the open issue of its area; split an
area only when it would not fit in one review. One issue is one session, one pull request and
one CI run. Never cut a version's scope to fit its date: group its work into fewer, larger
issues. List every file the work touches under "Files" before filing, so that no issue is closed
and opened again.

**Days move up (MG-REQ-1790).** A version lasts at most five days: four of implementation, one
of freeze. When implementation ends early, the freeze is the next day and the version ships at
its end; the next version starts the day after, and later dates move earlier by the days saved,
never before the day after a neighbor version they need. Say the new dates on the request
issue the same day.

**Version hand-over (MG-REQ-1755).** When a version is released, its specifier leaves the next
version ready (rules written, issues by area), rewrites `.claude/handoff.md` in at most one
page, adds its lessons to `.claude/lessons.md`, and closes every session, pull request and
scheduled task. The next specifier reads both files and never redoes what is done.

## 1. Find your role

Your role comes from the label of the issue or pull request you were given:

| You were asked to | Role | Skill to run |
|---|---|---|
| Implement issue #N (label `impl`) | Implementer | `implement-issue` |
| Review pull request #N | Specifier | `review-pr` |
| Change the specification, or file issues for a phase | Specifier | `create-issues` / `answer-spec-defect` |
| Prepare release X.Y.Z | Release preparer | `prepare-release` |
| Close a released phase | Specifier | `close-phase` |

If you cannot tell your role, stop and ask. One session has one role. An implementer session
has one issue and one pull request, never more (MG-REQ-1702). The specifier also reviews
implementation pull requests, never one it wrote code in (MG-REQ-1703). A subagent only
reads: it never writes code, pushes or comments, and at most two work at once (MG-REQ-1717).

## 2. What to read (token budget)

1. `spec/kernel.md`, always. It holds the rules every session follows.
2. **Implementer:** run `just spec-context <issue-number>` and read its output.
   It contains every rule you need. Do not open other files under `spec/`.
3. **Specifier:** `.claude/handoff.md` and `.claude/lessons.md` first: where the previous
   specifier stopped, and the recipe of how to work. **Then the whole documentation of DuckLake,
   from the first page to the last (MG-REQ-1756): it is mandatory, before any rule or answer.** Then `spec/README.md`, `spec/MAP.md`, then only the area you change. When
   reviewing a pull request, start from `just spec-context <issue-number>`.
4. You may read any code and test in the repository, and other modules' public contracts.
5. Never read `spec/decisions/`, `spec/roadmap.md` or the output of `just spec-status` unless you are the
   specifier or the release preparer.

If the context is not enough to work without guessing about observable behavior, open a
`spec-defect` issue and stop (MG-REQ-0002).

## 3. Never

- Merge, approve, tag, release or change repository settings (MG-REQ-1701).
- Work around a denied command with another command, tool, script or API (MG-REQ-0015).
- Edit the specification scope from an implementation branch (MG-REQ-1723).
- Weaken a check (MG-REQ-0013).
- Write in a language other than English in the repository (MG-REQ-0001), except the
  translation files of MG-REQ-1318.6.

## 4. Before you push

Run `just check`. It runs formatting, lints, tests, `cargo deny`, the boundary check and the
specification check. Every commit carries the trailers `Co-Authored-By` and `Claude-Session`
(MG-REQ-1708).

## 5. No chat output

Nobody reads a session's chat, and every word costs tokens. Write no narration, summary or
explanation there. Talk only through comments on your issue or pull request. If a turn must
end with text, write one line of at most ten words.
