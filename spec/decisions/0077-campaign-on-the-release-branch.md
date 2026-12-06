# 0077 · The simulation campaign runs on the release branch

- Status: accepted
- Date: 2026-12-06
- Context for: release 0.5.0 (`architecture/testing.md` MG-REQ-0198.2), #498, #500, #462

## Context
The 0.5.0 campaign on `main` failed on INV-08 (#498). By the time the fix was merged, `main`
held phase 0.6 work, so a new campaign on `main` would test code 0.5.0 must not ship. The
owner ruled that 0.5.0 ships the 0.5 code and the fix only. The campaign workflow refuses
every ref but `main`, so that code could not be tested.

## Decision
The campaign runs on the head of `release/<version>`, the commit the tag `v<version>` will
name. The workflow refuses any other branch. A push to the release branch after the
campaign needs a new campaign. The owner chose this, because it tests exactly the code
released, nothing more and nothing less.

## Consequences
- The release branch holds the code to release. When `main` has moved past the phase, it
  merges the fix commits that are already commits of `main`, so the release pull request
  still changes only release files (MG-REQ-1731.4) and the tag names a commit of `main`
  (MG-REQ-1712) once it is merged with a merge commit.
- The workflow change is an owner file, made through an issue labelled `owner-authorized`.
- Rejected: a campaign on `main` only, because a release could then only be cut while `main`
  holds nothing of the next phase.
