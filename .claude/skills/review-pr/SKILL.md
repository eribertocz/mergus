---
name: review-pr
description: Review one Mergus pull request against its issue and the specification, and post a verdict. Use when asked to review a pull request.
---

# Review a pull request

1. Confirm this session is the specifier session and wrote no commit of this pull request (MG-REQ-1703).
2. Read the pull request, its files and its issue with `gh api` REST calls
   (`repos/{owner}/{repo}/pulls/<n>`, `.../pulls/<n>/files`, `.../issues/<n>`); GraphQL and
   `gh pr`/`gh issue` are not available.
3. Read `spec/kernel.md` and the output of `just spec-context <issue>`. Open a rule's source file under `spec/` only when the context is not enough.
4. Check and record each finding with file and line:
   - Traceability: every rule of the issue has a passing test named after it; no test claims a rule the code does not implement.
   - Scope: only the issue's crate and files changed.
   - Behavior: nothing the rules do not define; deviations raised as issues.
   - Kernel: MG-REQ-0001 to MG-REQ-0017.
   - AI-native: a new command has `--json`, a `mergus schema` entry, `--dry-run` and an idempotency key when it changes state, stable identifiers and actionable diagnostics (MG-REQ-0192).
   - No AI inside: no language model, AI SDK or AI provider dependency or call (MG-REQ-0190); agent changes arrive only as reviewed branches (MG-REQ-0191).
   - Portability: paths handled as path types, printed with `/`; CI green on Linux, macOS and Windows (MG-REQ-0189).
   - Syntax: no notation of Mergus's own in project files; data operations in DuckDB or DuckLake syntax (MG-REQ-0383).
   - Review items: for every rule of the issue verified by `review <item>`, the diff meets the rule's statement, and in every diff the items below hold:
     - `no-invented-behavior` (MG-REQ-0002): nothing observable the rules do not define.
     - `refactor-separate` (MG-REQ-0014): no commit mixes a refactor with a behavior change; the
       `scope` check cannot see this.
     - `tests-first` (MG-REQ-0011): each rule's test is in the pull request and named after it.
     - `threat-model` (MG-REQ-1061): a new file written, process started, network connection
       or value read from outside updates `spec/security/threat-model.md`, or the body says
       why it adds no asset, boundary or attacker.
     - `no-workaround` (MG-REQ-0015): no denied command reached by another tool or script.
     - `world-class` (MG-REQ-0017): the common case needs no configuration; no second way to do
       the same thing; decisions carry their evidence; no known defect or half-made part. For a
       screen, look at its pictures against the eight points of MG-REQ-1455.
     - `owner-sees-screens` (MG-REQ-1464): each new or changed screen has its pictures and its
       count of controls and words, and the owner's yes is written in the pull request with
       its date. Show the owner one screen at a time, in few words. Without the yes the verdict
       is not `ready`.
     - `ui-sections` (MG-REQ-1421): the sections of the table, in its order, and none before it works.
     - `naming` (MG-REQ-0173): names state intent in full English words.
     - `types` (MG-REQ-0174): enums and newtypes instead of strings and flags for states.
     - `content-check-scope` (MG-REQ-0176): content checks cover the files the rule lists.
     - `thin-edges` (MG-REQ-0114): no decision about what a command does in a layer-7 crate.
     - `explicit-ports` (MG-REQ-0132): ports passed as arguments, never global or thread-local.
     - `no-rust-for-users` (MG-REQ-0101): no user feature that needs Rust.
     - `ai-same-doors` (MG-REQ-0182): AI features use the same commands and permissions.
     - `one-time-module` (MG-REQ-0154): civil dates, intervals and partition grains are computed
       by `mergus_contracts::time`; no other crate counts days, months or leap years.
     - `one-validator` (MG-REQ-0155): a document of the root `schemas/` is checked only by the
       function of `mergus-contracts`.
     - `new-invariant` (MG-REQ-0150): a new guarantee of the same kind is added as an invariant.
     - `dependency-criteria`, `dependency-wrapped` (MG-REQ-0185, MG-REQ-0186): a new dependency
       meets the criteria and, used by two crates, sits behind an own interface.
     - `no-manual-state` (MG-REQ-1306): no command asks the user to edit state by hand.
     - `name-constant`, `external-names-constant` (MG-REQ-1325, MG-REQ-0207): product and
       external names come from their one constant.
     - `no-ossie-parser` (MG-REQ-0231): no crate parses the semantic model.
     - `no-row-security` (MG-REQ-1015): no row-level security in Mergus.
     - `guards-from-base` (MG-REQ-1722): workflow changes keep guards running from the base.
     - `license-pledge` (MG-REQ-1743): no change of license terms.
     - `subagents-only-read` (MG-REQ-1717): no commit, push or comment was made by a subagent.
     - `spec-defect-stop`, `escalation` (MG-REQ-1710, MG-REQ-1709): a doubt about behavior is a
       `spec-defect` issue that blocks only its issue; only owner matters reach the owner.
   - Parallel work: the issue's "Depends on" is closed, and no open implementation pull request outside its "Parallel with" changes the same files (MG-REQ-1714).
   - Determinism, security and bound parameters where the change touches them.
5. Confirm CI is green: `gh api repos/{owner}/{repo}/commits/<head sha>/check-runs`.
6. Post one comment with findings by severity (blocking, should fix, note), the line `Verdict: ready | changes-needed | spec-defect`, and the trailer `Claude-Session: <id>`.
7. Never approve, never merge.

Keep findings short and concrete: file, line, problem, fix.
