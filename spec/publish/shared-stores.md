---
id: publish-shared-stores
title: Several machines and environments on one store
crate: mergus-publish
phase: "0.12"
status: draft
depends_on: [publish-sequence, environments-environments]
---

# Several machines and environments on one store

Findings A09, A10, A18, A20, A29 and A34 of the audit of 2026-12-25 (decision 0173). Most come from
reading the code: the issue first writes the test that shows the failure. A finding its test does
not show is closed with that test, and the rule stays.

### MG-REQ-0915 · What is kept is what was verified

Before the pointer moves, every gold table that the publication keeps MUST hold exactly the rows its
manifest pins, on any number of machines:

1. MG-REQ-0915.1: after its last commit, the run compares the version at which each kept table last changed
   with the one its current manifest gives. One that another run changed, such as one skipped by
   MG-REQ-0902.3, is not published: the run ends with its own next
   free `MG-09xx` code, exit code 4, retryable;
2. MG-REQ-0915.2: the snapshot of the manifest is the one of the run's own last commit, as that commit
   returns it, never one read afterwards.

- Kind: behavior
- Verify: test `mg_req_0915_kept_tables_are_verified`
- Depends: MG-REQ-0902, MG-REQ-0258
- Decision: 0173

### MG-REQ-0916 · A crash in a rollback leaves the truth

A manifest marked withdrawn (MG-REQ-0256) that an environment's pointer still names MUST count as
not withdrawn for every reader, and the next command that writes to that environment removes the marker.

- Kind: behavior
- Verify: test `mg_req_0916_marker_without_move_is_void`
- Depends: MG-REQ-0256, MG-REQ-1226
- Decision: 0173
