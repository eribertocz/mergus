---
id: ui-experience
title: Sections, capabilities, identity and quality of the UI
crate: none
phase: "0.11"
status: draft
depends_on: [ui-integration]
---

# UI experience

| Section | Answers | Phase |
|---|---|---|
| Home | Is everything OK, what is happening, and what waits for me? | 0.11 |
| Flow | Where does each table come from and where does it go? Connections → raw → the layers of models → gold, and what a run does | 0.11 |
| Stored data | What does each stored table hold? Raw, stored intermediate and gold, with their rows | 0.11 |
| Runs | What runs now, what ran, and what is scheduled? | 0.11 |
| Incidents | What do I do? One page per problem, closing itself when solved | 0.11 |
| Changes | What waits to be published? | 0.12 |
| Connections | Where does it come from? Each source, with the way to add one | 0.11 |
| Models | Which models are there? By layer, with the way to add one (from phase 0.12) | 0.11 |
| Settings | What is protected, who is told, and is Mergus well installed? | 0.11 |

### MG-REQ-1421 · One level of navigation

The navigation MUST have exactly the sections of this table, in this order, without submenus:

1. MG-REQ-1421.1: no section is shown before it works, and none is shown as coming later.
2. MG-REQ-1421.2: the environment is in the frame (MG-REQ-1442.1), not in the navigation. Choosing it
   shows its name and its last publication; from phase 0.12 it opens the page of MG-REQ-1445.
3. MG-REQ-1421.3: on a narrow screen the bar holds Home, Flow, Runs, Incidents and "More", and marks the
   section from which the person came.
4. MG-REQ-1421.4: the number of open incidents stands beside Incidents, and nothing when there is none. No other
   section has a number, but Changes (MG-REQ-1467.5).

- Kind: behavior
- Verify: review `ui-sections`
- Phase: 0.10
- Decision: 0171, 0185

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
- Phase: 0.12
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
- Phase: 0.12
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
- Phase: 0.12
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
- Phase: 0.10

### MG-REQ-1427 · Visual identity

Standalone mode MUST use the Mergus identity (the logo below; cyan and a cool gray; Space Grotesk, Inter,
JetBrains Mono; dark, light, high contrast and system themes) expressed only as design tokens, with the
values of MG-REQ-1480. The owner approved the logo on 2026-12-26:

1. MG-REQ-1427.1: it is three columns of one height, read from left to right as the layers of Mergus: three loose
   dots are raw; a dot and a short bar, intermediate; one whole bar, the only one in color, gold. They are
   also extract, load and transform.
2. MG-REQ-1427.2: its drawings are these files of `spec/ui/logo/`, used as they are and never drawn again:

   | File | Use |
   |---|---|
   | `mergus-mark.svg`, `mergus-mark-dark.svg` | The logo on a light and on a dark ground |
   | `mergus-mark-small.svg`, `mergus-mark-small-dark.svg` | The same at 32 pixels or less |
   | `mergus-mark-mono.svg` | One ink, that of the text: high contrast, print, and a ground of color |
   | `mergus-horizontal.svg`, `mergus-horizontal-dark.svg` | The logo with its word |
   | `mergus-favicon.svg`, `mergus-icon.svg` | The tab of the browser; the icon of the application |
   | `mergus-moving.svg`, with its `-dark` | The logo that forms, again and again (MG-REQ-1427.5) |
3. MG-REQ-1427.3: the drawing follows the ground it is on, not the theme: on the bar it is the dark one. It has no
   gradient, shadow, outline or turn, its first two columns never have color, and it keeps free around it at
   least the width of one column.
4. MG-REQ-1427.4: its word is `mergus`, in lower case, in Space Grotesk 600, at the right of the drawing and in
   the color of the dots.
5. MG-REQ-1427.5: it moves only where there is nothing to show yet, and with one sentence: while `mergus ui` opens,
   when that takes more than 500 ms, and in Home while the first load of a new project runs. It forms, stays whole for
   a second and begins again (`mergus-moving.svg`), so that a slow computer never looks stopped. It never delays what is ready, and it is still when the
   person asked for less motion. Data that loads shows the form of what comes, never the logo.
6. MG-REQ-1427.6: inside Ceyx the logo of Mergus is not shown. Where Ceyx says which module something comes
   from, Mergus is its name, in text.

- Kind: behavior
- Verify: review `ui-identity-tokens`
- Phase: 0.10
- Decision: 0177, 0183, 0184, 0188

### MG-REQ-1455 · The bar of every screen

Every screen MUST meet all of this before its pull request is ready, and the pull request shows
it with pictures of the screen in light and dark, at 1440 and at 390 pixels wide:

1. MG-REQ-1455.1: a person who never saw the screen can say in five seconds what it tells and what
   to do next: one title, one main action, and the worst news first.
2. MG-REQ-1455.2: it is built only from the components of `ui/`. Each component exists once, has
   its states (rest, hover, focus, pressed, disabled, loading, error) and a page in the
   catalog of components, where the check `ui` compares its picture with the approved one.
3. MG-REQ-1455.3: spaces, sizes, radii, shadows, colors and times come from the tokens of
   MG-REQ-1439. Spacing follows steps of 4 pixels, numbers in columns align by their digits, and
   nothing moves when data arrives.
4. MG-REQ-1455.4: every action answers within 100 ms, can be undone or is confirmed before, and is
   reached with the keyboard. Motion lasts at most 200 ms, explains a change, and is off when the
   system asks for less motion.
5. MG-REQ-1455.5: words are those of the person's work, not of Mergus's inside. A technical term
   appears with its meaning, and no text says that something failed without saying what to do.
6. MG-REQ-1455.6: red means a failure and nothing else; a color is never the only sign of a state.
7. MG-REQ-1455.7: the code behind what is shown (SQL, file or command) is one click away at most,
   so that the business person and the technician use the same screen.
8. MG-REQ-1455.8: nothing is there without use: a setting, a box, a line or a number that changes
   no decision is removed.

- Kind: behavior
- Verify: test `mg_req_1455_components_states_and_pictures`
- Phase: 0.10
- Depends: MG-REQ-1438, MG-REQ-1439
- Decision: 0144

### MG-REQ-1481 · Motion that is felt, not seen

The UI MUST feel smooth and calm, as the approved prototype does (owner, 2026-12-26):

1. MG-REQ-1481.1: all motion uses one curve, `cubic-bezier(.2, .8, .2, 1)`, and two times, 120 ms for what
   answers a pointer or a key and 200 ms for what enters, leaves or changes place. They are tokens; no
   component writes its own.
2. MG-REQ-1481.2: only opacity and position or scale are animated, never a size that moves the text around it.
   What enters moves 8 pixels at most. Nothing bounces, blinks or loops, but the sign of what is running
   and the logo of MG-REQ-1427.5, which has its own time of 3.4 s.
3. MG-REQ-1481.3: a motion can be interrupted: a second action starts from where the first one is, and
   nobody waits for a motion to end. Going back restores the place and the scroll.
4. MG-REQ-1481.4: on the reference machine of the CI, opening a panel, changing section, scrolling rows and
   moving the map drop no more than 1 % of their frames at 60 per second.
5. MG-REQ-1481.5: depth comes from the ground, one soft shadow and space. No gradient decorates and no
   line stands where space is enough.

- Kind: behavior
- Verify: test `mg_req_1481_motion_uses_tokens_and_drops_no_frames`
- Phase: 0.10
- Depends: MG-REQ-1438, MG-REQ-1455
- Decision: 0177

### MG-REQ-1464 · Clean first, and the owner sees each screen

No screen MUST ever overwhelm the person who opens it, and a new screen is part of Mergus only after the owner saw it
and said yes:

1. MG-REQ-1464.1: always in sight is only what a person uses in almost every visit. The rest is one
   click away ("⋯", "More details"), or appears by itself when it has something to say. What is
   doubtful is left out.
2. MG-REQ-1464.2: a panel gives its answer without scrolling: one state, one sentence, one main
   button. A fact is said once on a screen.
3. MG-REQ-1464.3: the pull request counts, for each screen, the controls and the words in sight at
   1440 and at 390 pixels, beside those of the same screen of the prototype. More of either needs a
   reason, and "useful to know" is not one.
4. MG-REQ-1464.4: as soon as a screen works with real data, its session puts in the pull request the
   pictures of MG-REQ-1455, and the specifier shows them to the owner, one screen at a time and in
   few words. The pull request is not merged before the owner said yes to each of its screens. The
   yes is written there by the specifier, with its date.
5. MG-REQ-1464.5: the prototype that `.claude/handoff.md` names shows the direction the owner
   approved on 2026-12-25. The rules win over it, and what a screen does otherwise is said with its pictures.
   A later change of what is always in sight on an approved screen is shown again.

- Kind: process
- Verify: review `owner-sees-screens`
- Phase: 0.10
- Depends: MG-REQ-1455
- Decision: 0171
