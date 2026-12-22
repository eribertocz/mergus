---
id: ui-experience
title: Sections, capabilities, identity and quality of the UI
crate: none
phase: "0.10"
status: draft
depends_on: [ui-integration]
---

# UI experience

| Section | Answers |
|---|---|
| Home | Is everything OK? Only what has a problem, with cause and action |
| Map | Where? Graph sources → raw → models → gold → Menura with lenses (health, freshness, duration, cost, PII) |
| Runs | What is happening now? Live timeline of stages and segments |
| Environments | What differs? Model, schema and value-level data diffs; promote and roll back |
| Incidents | What do I do? One page per problem, closing itself when solved |
| Settings | Is it safe? Permissions review, secret origins, PII queue |

### MG-REQ-1421 · Six sections, no submenus

The navigation MUST have exactly the six sections of this table, without submenus.

- Kind: behavior
- Verify: review `ui-six-sections`

### MG-REQ-1422 · Time machine

A time control MUST render every view as it was at a chosen time, from pinned manifests:

1. MG-REQ-1422.1: the user picks a publication or a time; the manifest is the one MG-REQ-1123.2
   gives, and every part of every section is read from it and from the `ops` rows up to then.
2. MG-REQ-1422.2: while the past is shown, the frame says so in words and color, every action
   that changes something is off with its reason, and "now" is one key away.
3. MG-REQ-1422.3: rows of a table are read at the snapshot of that manifest. A table whose
   snapshot is gone from the rollback window shows its contract, quality and lineage, and says
   that its rows are no longer kept.
4. MG-REQ-1422.4: two times can be compared: tables, columns, rows and states that differ.

- Kind: behavior
- Verify: test `mg_req_1422_time_machine_uses_manifests`
- Depends: MG-REQ-1123, MG-REQ-0252
- Decision: 0144

### MG-REQ-1423 · Impact radius before acting

Before promote, rollback or backfill, the UI MUST show what changes and by how much, filtered by
user:

1. MG-REQ-1423.1: from Mergus alone: every gold table and column that changes, directly or
   downstream, with rows and sums before and after (MG-REQ-1221), its owner, and its readers in
   the project. For a backfill, the periods it recomputes in each table.
2. MG-REQ-1423.2: when the pinned Menura gives its model-dependencies contract, the metrics and
   dashboards that read those columns. While it does not, the UI says "metrics not known: this
   Menura does not give them", and never that nothing is affected.
3. MG-REQ-1423.3: a number not computed yet is written so, with a way to compute it. The user may
   go on without it, and the audit entry says what was not known.

- Kind: behavior
- Verify: test `mg_req_1423_impact_radius_filtered`
- Depends: MG-REQ-1221, MG-REQ-1450
- Decision: 0144

### MG-REQ-1424 · Trust page and badges

The UI MUST offer a business-facing trust page per area and SVG badges
(`/badge/<stable-ref>.svg`) that respect permissions:

1. MG-REQ-1424.1: an area is a gold schema. Its page lists its tables in business words: what
   each holds, its owner, until when its data go, whether its tests pass, and the open incidents.
2. MG-REQ-1424.2: a badge shows the state of a table or an area with word and color, and the
   time of its data. It is drawn from the current manifest at each request, holds no script, and
   for a name the user may not see it answers as for one that does not exist.
3. MG-REQ-1424.3: the page prints well and is saved as one HTML file with no outside reference.

- Kind: behavior
- Verify: test `mg_req_1424_trust_page_and_badges`
- Decision: 0144

### MG-REQ-1425 · Plain explanations without AI

Plain-language explanations MUST come from deterministic templates, never from AI or
external services. Each template has a key in the message files (MG-REQ-1318), takes only the
members of a contract document, and never says more than they hold.

- Kind: behavior
- Verify: review `ui-template-explanations`

### MG-REQ-1426 · Responsiveness and accessibility

Interactions MUST stay under 200 ms INP (internal target 100 ms), first load under 1 s, fluid
with 10,000 models; the UI MUST meet WCAG 2.2 AA, show states with color, icon and text,
offer a table alternative to the graph, and be fully usable by keyboard.

- Kind: behavior
- Verify: test `mg_req_1426_ui_performance_and_accessibility`

### MG-REQ-1427 · Visual identity

Standalone mode MUST use the Mergus identity (logo with the merging crest, palette Merganser
Teal, Serrator Red, Rust, Bone, Ink; Space Grotesk, Inter, JetBrains Mono; dark, light, high
contrast and system themes) expressed only as design tokens. The final logo and mockups are
designed during implementation.

- Kind: behavior
- Verify: review `ui-identity-tokens`
