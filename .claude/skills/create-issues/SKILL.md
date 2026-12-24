---
name: create-issues
description: File the implementation issues of one roadmap phase from the specification. Use when asked to create issues for a phase.
---

# Create the issues of a phase

1. Read `spec/README.md`, `spec/roadmap.md` (the phase only), the decisions its row names, and the output of `just spec-status`. What the row or its decisions promise and no rule says yet, such as the requests of another module (decision 0168), needs its rule first.
2. List the phase's rules not yet `done`. Group them by area of work: one area per issue, two small areas together when they fit one review, neither tiny nor huge, split only when it would not fit in one review; never cut the version's scope to fit its date (`issue-size`, MG-REQ-1705), dependencies first. Before filing, check every file the work will touch and list it under "Files".
3. For each group, run `just spec-issue <IDs>` and file the issue with its output: milestone = phase, labels `impl` and the crate.
4. Fill "Depends on" and "Parallel with" (MG-REQ-1714): issues that change the same crate or the same file depend on each other in order; only issues that change no file in common are parallel. Write `None` when there are none.
5. Set `Current phase:` in `spec/roadmap.md` to this phase, in a specification pull request (MG-REQ-0167).
6. Report the list of issues filed. Do not implement.
