---
id: governance-workflow
title: Roles, issues, pull requests, reviews and releases
crate: none
phase: "0.1"
status: draft
depends_on: [kernel, governance-enforcement]
---

# Workflow

## 1. Roles

| Role | Actor | Does | Never |
|---|---|---|---|
| Owner | The human maintainer | Merges pull requests, creates release tags, answers `needs-owner` issues | — |
| Specifier | Claude Code session, label `spec` | Changes `spec/`, files issues from the roadmap, answers `spec-defect` issues, reviews implementation pull requests and posts a verdict | Writes implementation code, reviews a pull request it wrote code in, approves, merges, tags |
| Implementer | A new Claude Code session per issue, label `impl` | Implements one issue: branch, commits, one pull request | Edits `spec/`, reviews, merges, tags |
| Release preparer | Claude Code session, label `release` | Opens the release pull request | Tags, publishes |
| CI | GitHub Actions | Runs blocking checks; publishes after a tag | — |

All sessions act through the owner's GitHub account. Separation is enforced by the
mechanisms of `governance/enforcement.md`, not by goodwill.

### MG-REQ-1701 · Only the owner merges and tags

Merging into `main`, approving pull requests, creating tags, publishing releases and changing
repository settings MUST be done only by the owner.

- Kind: process
- Verify: check `deny-rules`

### MG-REQ-1702 · One session, one pull request

Every implementation pull request (branch `issue-…`) MUST be written by exactly one session
that has authored no other implementation pull request. All its commits MUST carry the same
`Claude-Session:` trailer, and that value MUST NOT appear in any other implementation pull
request of the repository. Specification and release pull requests are written by the
specifier or release preparer session, which MAY author several.

- Kind: process
- Verify: check `session-identity`
- Decision: 0003

### MG-REQ-1703 · Independent review

Every implementation pull request MUST receive a review comment from a session whose
`Claude-Session:` differs from the author's and from any session that wrote code in the same
pull request.

- Kind: process
- Verify: check `independent-review`

## 2. Life of a change

1. **Issues.** For a roadmap phase, the specifier runs `just spec-issue` for each group of
   rules and files the issues: milestone = phase, labels = `impl` plus crate, body with
   "Depends on" and "Parallel with".
2. **Implementation.** A new implementer session takes the next unblocked issue
   (`just next-issue`), creates `issue-<n>-<short-name>`, writes failing tests first, makes
   them pass, runs `just check`, opens the pull request.
3. **Review.** The specifier session runs the `review-pr` skill and posts one comment with
   findings by severity and a verdict: `ready`, `changes-needed` or `spec-defect`.
4. **Fixes.** On `changes-needed`, the same implementer session pushes new commits. It never
   force-pushes after review started.
5. **Merge.** The owner merges pull requests that have green CI and a `ready` verdict.
6. **Status.** `just spec-status` prints the state of every rule on demand.
7. **Release.** When every gate of a phase is green, the release preparer opens
   `release/<version>`. The owner merges it and pushes the tag `v<version>`. CI publishes.

### MG-REQ-1704 · Issue contents

Every implementation issue MUST contain: the rule IDs it covers, the crate, the "Read" list
produced by `just spec-issue`, acceptance criteria as test names, out of scope, the files it
may change ("Files"), "Depends on" and "Parallel with". An implementer that finds one missing MUST open a `spec-defect` issue
and stop.

- Kind: process
- Verify: check `issue-format`
- Decision: 0003

### MG-REQ-1705 · Issue size

An implementation issue is cut by type of work: one area per issue (for example scheduling,
release files, error codes), neither tiny nor huge (platform rule, owner 2026-12-20; Ornis
FLU-4.3 and FLU-4.4).

1. One issue is one session, one pull request and one CI run, so rules of one area that fit
   in one review MUST share one issue.
2. Two small areas that together fit in one review SHOULD share one issue, preferably areas
   that touch the same crates (owner, 2026-12-20). An area is split into several issues only
   when it would not fit in one review.
3. A version's scope is not cut to fit its date: its work is grouped into fewer, larger issues
   (owner, 2026-12-20). What is still not complete on the date moves on (MG-REQ-1790).
4. Before filing an issue, the specifier MUST check every file the work will touch and list
   them under "Files" (MG-REQ-1704), so the session is never blocked by a missing file.
5. A fix, a text, a check or a tool of an area SHOULD join the open issue of that area rather
   than open a new one (Ornis request, 2026-12-20).

- Kind: process
- Verify: review `issue-size`
- Decision: 0139, 0140

### MG-REQ-1706 · Pull request contents

Every pull request MUST fill the template: issue number, rule IDs covered, the test proving
each rule, deviations raised as issues, and the self-check list.

- Kind: process
- Verify: check `pr-format`

### MG-REQ-1707 · Branch names

Merged into MG-REQ-1731.1 (decision 0124).

- Kind: process
- Verify: check `scope`
- Status: retired
- Decision: 0124

### MG-REQ-1708 · Commits

Commits MUST follow Conventional Commits with the issue number, and carry the
`Co-Authored-By` and `Claude-Session` trailers.

- Kind: process
- Verify: check `commit-format`

### MG-REQ-1714 · Parallel only without conflicts

Each issue MUST be implemented by a new session. Two issues MAY be implemented in parallel
only when they change no file in common, so that their pull requests cannot conflict; the
specifier lists them in each other's "Parallel with". Issues that change the same file MUST
NOT be parallel: the later one names the earlier one in "Depends on". Two issues of one crate
that change different files MAY be parallel. These do not count as files in common, and a pull
request that conflicts only there merges `main`, keeps both sides and passes CI again before it
is merged (owner, 2026-12-20):

1. the root `Cargo.lock`, which Cargo regenerates;
2. the lists that each issue only extends with entries of its own: the error catalog
   (`crates/mergus-cli/errors/` and the code list of `crates/mergus-cli/src/catalog.rs`), the
   command table of the CLI, the list of modules of a crate, and the dependencies in a
   crate's `Cargo.toml` when each issue adds or moves a different one. The specifier reserves each
   parallel issue's new error codes by number in its body, so that two never take the same
   code. An implementer session MUST NOT start an issue while an open implementation pull
request belongs to an issue that is not listed in its "Parallel with".

- Kind: process
- Verify: review `parallel-without-conflicts`
- Decision: 0035, 0140

### MG-REQ-1717 · Subagents only read

A session MAY start a subagent only for a short task that reads: a search across many files that
returns its conclusion, or a second independent review for security or errors, which receives
the code and the rules and never the opinion of who asks.

1. A subagent MUST NOT write code, push, comment on GitHub or start another subagent, and a
   session MUST NOT have more than two at work at once.
2. A session SHOULD NOT start one for what a few queries of its own answer, and MUST confirm
   in the code what a subagent says before it relies on it.
3. The review of a subagent is an addition: it never takes the place of the review of
   MG-REQ-1703, and gives no permission to anyone.

- Kind: process
- Verify: review `subagents-only-read`
- Phase: 0.9
- Depends: MG-REQ-1702, MG-REQ-1703
- Decision: 0167

## 3. Doubts and escalation

| Doubt | Who decides | How |
|---|---|---|
| Invisible from outside the crate | Implementer | Decides and explains in the pull request |
| Observable behavior | Specifier | `spec-defect` issue → spec pull request (+ decision record if a rule changes meaning) |
| Owner-level | Owner | Issue labelled `needs-owner` |

### MG-REQ-1709 · What reaches the owner

The specifier MUST label an issue `needs-owner` only when the decision is irreversible,
changes a released public contract, affects security or privacy, touches licensing,
trademarks or cost, or contradicts an approved decision. The issue MUST state the options,
their consequences and a recommendation. Every other doubt is decided by the specifier.

- Kind: process
- Verify: review `escalation`

### MG-REQ-1710 · Spec defects block only their issue

An implementer that opens a `spec-defect` issue MUST stop work on its issue. Other issues
continue.

- Kind: process
- Verify: review `spec-defect-stop`

## 4. Releases

### MG-REQ-1711 · Release pull request

Merged into MG-REQ-1739 (decision 0124).

- Kind: process
- Verify: check `pr-format`
- Status: retired
- Decision: 0124

### MG-REQ-1712 · Tags trigger publishing

Merged into MG-REQ-1715 (decision 0124).

- Kind: process
- Verify: check `release-trigger`
- Status: retired
- Decision: 0124

## 5. The owner's queue

`just owner-queue` lists, in this order: pull requests ready to merge, `needs-owner` issues,
and a release ready to tag. It is the only list the owner needs.

### MG-REQ-1713 · Owner queue

`just owner-queue` MUST list exactly the open pull requests with green CI and a `ready`
verdict, the open `needs-owner` issues, and any merged release pull request without a tag:

1. MG-REQ-1713.1: green CI means every required check of MG-REQ-1727 has a check run with
   conclusion `success` or `skipped` on the head commit, as GitHub's ruleset counts them;
2. MG-REQ-1713.2: a `ready` verdict is read as the `independent-review` guard reads it
   (MG-REQ-1734); a pull request outside that guard's branches needs none;
3. MG-REQ-1713.3: a release pull request without a tag is a merged pull request whose head
   branch is `release/<version>` and for which no tag `v<version>` exists;
4. MG-REQ-1713.4: each item is one line `<kind> #<number> <title> <url>`, with kind `merge`,
   `needs-owner` or `tag`, in that order of kinds and by ascending number within a kind. With no
   item, the command prints nothing and exits 0.

- Kind: process
- Verify: test `mg_req_1713_owner_queue_lists_ready_items`
- Decision: 0013

### MG-REQ-1715 · Release trigger check

Only a tag `v<semver>` pushed by the owner on a commit of `main` MAY start the publishing
pipeline of `distribution/`. The `release-trigger` check of `cargo xtask ci` MUST fail when a
workflow under `.github/workflows/` grants `contents: write`, `packages: write` or `id-token:
write` and is triggered by anything other than `push` of tags matching `v*`.

- Kind: process
- Verify: check `release-trigger`
- Decision: 0009, 0124

### MG-REQ-1756 · The specifier masters DuckLake and DuckDB

Before it writes or changes a rule, files an issue or answers a doubt, each specifier MUST master the documentation of DuckLake and of DuckDB, of the pinned versions (owner, 2026-12-29):

1. MG-REQ-1756.1: of DuckLake all of it is read, from the first page to the last: the folder `docs/stable` of `https://github.com/duckdb/ducklake-web`. A summary, a search or memory does not take its place.
2. MG-REQ-1756.2: of DuckDB, the folder of the pinned version under `docs/` of `https://github.com/duckdb/duckdb-web`, whole for what Mergus is built on: `sql`, `data`, `configuration`, `operations_manual`, `internals`, `guides/performance`, `clients/rust`, the
   Python client less its generated reference, and the extensions that MG-REQ-0194 allows. Any other page, such as another client or extension, is read before the first rule or answer that touches it.
3. MG-REQ-1756.3: `.claude/handoff.md` says which commit and which folders of each were read, and when. When either has a new version, its changes are read before that version is pinned.
4. MG-REQ-1756.4: what DuckLake or DuckDB already does is used and never written again in Mergus, and a rule about the store names what it uses of them.
5. MG-REQ-1756.5: a claim about either is tried with the pinned version before it becomes a rule or is told to the owner.

- Kind: process
- Verify: review `release-policy`
- Phase: 0.10
- Decision: 0201
