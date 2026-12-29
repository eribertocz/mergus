---
id: ui-sections
title: The frame of the UI and what each section shows
crate: none
phase: "0.11"
status: draft
depends_on: [ui-experience, ui-api]
---

# Frame and sections

The sections of `ui/experience.md` share one frame: the project's name, the environment, the
time shown, the search and the state of the connection. Flow has its own file (`ui/map.md`),
and so has the page of a model (`ui/model-studio.md`).

| Section | First thing the user reads | Its actions |
|---|---|---|
| Home | "Everything is OK" or what is not, worst first | Open the incident, add data, run |
| Runs | The run in progress, then the past ones and what is scheduled | Run, backfill, stop, retry, schedule |
| Stored data | The tables stored, as a tree | Look, download |
| Connections (`ui/lists.md`) | Which source does not answer | Add data, check, edit |
| Models (`ui/lists.md`) | Which model needs something | Open |
| Environments (from the frame) | Which one is ahead, and by what | Compare, promote, roll back |
| Incidents | What broke, since when, what to do | Open the cause, retry |
| Settings | What is protected and what waits for a decision | Decide, set the alerts, save a copy |

### MG-REQ-1442 · One frame for every section

Every screen MUST have the same frame and the same behavior:

1. MG-REQ-1442.1: when the project has more than one environment (MG-REQ-1474), the one shown is always visible,
   `prod` marked with a color, an icon and its name; changing it changes every part of the screen at once.
2. MG-REQ-1442.2: the address of the page holds the section, the object, the environment, the
   time shown and the filters, by stable reference (MG-REQ-1441.4), so that a link opens the
   same screen for another person; back and forward work.
3. MG-REQ-1442.3: Ctrl+K (Cmd+K) opens a search over models, tables, columns, sources, runs,
   incidents and actions. It answers in under 100 ms with 10,000 models, tolerates one typing
   error in words of five letters or more, and an action it finds opens its confirmation, never
   runs at once.
4. MG-REQ-1442.4: each part of a screen has five states: loading (its shape, after 200 ms),
   empty (what it is for and the first step), error (the three parts of MG-REQ-1433.3 and a
   retry), stale (the connection was lost, since when) and ready. A value not known is written
   "not known" with its reason, never 0 or blank.
5. MG-REQ-1442.5: times are shown in the project's time zone with the relative form beside
   them, and the UTC value on demand.

- Kind: behavior
- Verify: test `mg_req_1442_frame_links_search_and_states`
- Phase: 0.10
- Decision: 0144

### MG-REQ-1443 · Home

Home MUST answer five questions, in this order, each in one line or one short list: is there a problem, what
is happening now, what ran lately, what waits for me, and where do I begin:

1. MG-REQ-1443.1: the sentence comes from `mergus status` and the open incidents: OK when every
   published table is healthy and no incident is open; otherwise how many tables fail or warn.
2. MG-REQ-1443.2: under it, one card per problem, failing before warning, then by the number of
   tables downstream, with the cause in words (MG-REQ-1425), since when, its owner, what it
   affects, and one action.
3. MG-REQ-1443.3: then the run in progress with how many tables are done, or, with none, the next scheduled run or
   that nothing is scheduled; and the last three runs with when, how each ended and how long it took. Each leads
   to Runs. Healthy tables are one line with their number, not a list.
4. MG-REQ-1443.4: a project that never published shows the way to the first table
   (MG-REQ-1451) in place of all this. One that has saved data and published nothing is
   not a problem: it shows its tables and offers to make a model of them or to publish them. A draft of "Add data" is kept and offered to go on.
5. MG-REQ-1443.5: "Waits for you" lists what works and needs a decision: columns that look personal, drafts not finished,
   and sheets that nothing reads (MG-REQ-0462.5). It is never shown as a problem, and is absent when empty.
6. MG-REQ-1443.6: "Add data" and "Run now" stand at the top, always in sight.

- Kind: behavior
- Verify: test `mg_req_1443_home_shows_only_problems`
- Depends: MG-REQ-1121, MG-REQ-1125
- Decision: 0144, 0185

### MG-REQ-1444 · Runs

Runs MUST show every run of the environment, whoever started it, in three parts of one page: "Now", "History" and
"Scheduled":

1. MG-REQ-1444.1: a run in progress is a timeline of stages and steps that moves with the live
   events (MG-REQ-1432): waiting, running, reused, done, failed, with rows and time each. The
   remaining time is shown only from three earlier runs on, as a range.
2. MG-REQ-1444.2: a past run gives its actor, plan, exit code, durations against the median of
   the last ten, tests, rows per table and its publication; for each model, why it ran or was
   reused (`mergus why`).
3. MG-REQ-1444.3: a failed run opens at its first error: message, cause, fix, the model's text
   with the line marked, and the failing rows that MG-REQ-1106 keeps.
4. MG-REQ-1444.4: "Run" shows the plan first: what runs, what is reused and why. "Backfill" asks
   for the period and shows what it recomputes.
5. MG-REQ-1444.5: "Stop" ends a run as an interruption of the terminal does: nothing half
   published, and the next run goes on from what is done.
6. MG-REQ-1444.6: two runs can be compared: duration, rows and models that differ.
7. MG-REQ-1444.7: "Scheduled" lists each trigger (MG-REQ-0733) by its name, with when it runs in words and its next time, and
   pauses, resumes and changes it as MG-REQ-1462 says. "Schedule a run" adds one.

- Kind: behavior
- Verify: test `mg_req_1444_runs_followed_and_explained`
- Depends: MG-REQ-1432, MG-REQ-1316, MG-REQ-1106
- Decision: 0144, 0185

### MG-REQ-1445 · Environments

Environments MUST show what differs between two environments and move a publication with full
knowledge:

1. MG-REQ-1445.1: each environment has its current manifest, when and by whom it was published,
   and how many models differ from prod.
2. MG-REQ-1445.2: comparing shows the document of `mergus diff` in three views: models with the
   text of each version side by side, columns, and data: rows, sums and tests. A model computed
   in both environments also shows the rows that differ by key, at most 1,000, read on demand.
3. MG-REQ-1445.3: promote and roll back show the dry run of the command, the impact of
   MG-REQ-1423 and the confirmation of MG-REQ-1307, in that order. The user types the name of
   the environment, as in the terminal.
4. MG-REQ-1445.4: the history lists the manifests of the rollback window; one that can no
   longer be restored says why.

- Kind: behavior
- Verify: test `mg_req_1445_environments_compared_and_promoted`
- Phase: 0.12
- Depends: MG-REQ-1221, MG-REQ-1222, MG-REQ-1226, MG-REQ-1307
- Decision: 0144

### MG-REQ-1446 · Incidents

Each incident of `ops.incidents` MUST have one page that a person who does not know the project
can act on:

1. MG-REQ-1446.1: what happened, since when, the cause and the root (MG-REQ-1125.1), what it
   affects downstream, its owner, and the steps to solve it, from the error's fix.
2. MG-REQ-1446.2: the page links to the run, the model and the rows of the failure, and shows
   what changed since the last good run: the project's files, the schema of the sources and the
   volumes.
3. MG-REQ-1446.3: it closes itself when Mergus resolves the incident, and says what solved it.
   Nobody closes an incident by hand.
4. MG-REQ-1446.4: the list holds the open ones first and the resolved ones as long as `ops`
   keeps them.
5. MG-REQ-1446.5: a way out that is a change outside Mergus, as a value to correct in the source, gives the
   instruction and the rows to copy first, and "Run again" after them.

- Kind: behavior
- Verify: test `mg_req_1446_incident_page_leads_to_the_fix`
- Depends: MG-REQ-1124, MG-REQ-1125
- Decision: 0144

### MG-REQ-1447 · Settings

Settings MUST show what the project may reach and protect, and change only what this rule
names:

1. MG-REQ-1447.1: nothing of a source is here: its state, its check and its secret (MG-REQ-1009) are in Connections
   (MG-REQ-1478), each secret with its origin and whether it resolves, never its value.
2. MG-REQ-1447.2: PII: every labelled column with its action and the columns that wait for a
   decision, each a link to that column in Stored data, where it is
   decided (MG-REQ-1473).
3. MG-REQ-1447.3: the findings of `mergus doctor`, each with its fix, and the destinations of
   the network.
4. MG-REQ-1447.4: the alert channel, whether it is set, without its address. Schedules are in Runs (MG-REQ-1444.7).
5. MG-REQ-1447.5: standalone, where the frame changes theme, density and language
   (MG-REQ-1439.4).
6. MG-REQ-1447.6: standalone, one sentence says that whoever signs in may do everything
   (MG-REQ-1410.3).
7. MG-REQ-1447.7: Storage: the kind of catalog, where each part of the project is, whether the data is encrypted, the size of each schema and of its earlier
   versions (MG-REQ-0538, MG-REQ-0543, MG-REQ-0545.4), how long they are kept, which can be changed there (MG-REQ-0545.3), and the commands that move them (MG-REQ-0535, MG-REQ-0539).

- Kind: behavior
- Verify: test `mg_req_1447_settings_show_access_without_values`
- Depends: MG-REQ-1009, MG-REQ-1004, MG-REQ-1410
- Decision: 0144, 0185, 0201

### MG-REQ-1466 · Stored data: what is stored, as a tree

The section Stored data MUST show every table that Mergus stores in the environment, as an explorer of a
database does:

1. MG-REQ-1466.1: at its left a tree with one search over all of it: Raw by connection, each with the icon
   of its kind, the models of intermediate that are stored (MG-REQ-0640), and Gold;
   under each table, its columns with their types. Under a connection to a database, also its tables that
   are not loaded, dimmed, read from the catalog of the database when the connection is opened, never a
   row. Above the connections, one filter for each kind the project has (Databases, Files, APIs), with
   its number, and "All", which is chosen on entering; with a single kind there are no filters. The
   search always covers every kind. With 10,000 tables it opens under 1 second.
2. MG-REQ-1466.2: a table chosen shows its rows (MG-REQ-1460), its columns and its history, with its state,
   its size and when it was last written in one line. Only a gold table can be downloaded
   (MG-REQ-1463.5).
3. MG-REQ-1466.3: one line says that the models with `stored: false` are computed when they are read, and are under
   Models. A model that is not stored never appears here as if it were.
4. MG-REQ-1466.4: from a table one goes to the model that writes it, and to its node of the map.
   Nothing here changes a row. What is changed is what the project declares (MG-REQ-1473).

- Kind: behavior
- Verify: test `mg_req_1466_stored_tables_explored_as_a_tree`
- Depends: MG-REQ-0531, MG-REQ-1460
- Decision: 0171, 0185, 0201

### MG-REQ-1473 · One click looks, the menu holds the rest

In the tree of MG-REQ-1466 one click MUST only look, and never change anything: on a connection it opens the
panel of point 6, on a table its rows, on a column that column in them. A double click does no more than
one. The rest is in a menu that opens with the secondary click, with a "⋯" that appears on hover and
focus, and with the keyboard, the most used first, and only what serves that table where it is:

| In Stored data, the menu of | offers |
|---|---|
| any table | its rows, copy its name, create a model from it, its history, its node in Flow |
| a raw table | also load or load again, "Publish as it is", which writes the model that copies it (MG-REQ-1451.4), and "Remove" (MG-REQ-1482) |
| a table of a model, intermediate or gold | also open its model, where it is edited and published; gold, also download |
| a column of raw | copy its name, where it comes from (MG-REQ-1450), personal data (point 1), its type and the key (point 3) |
| any other column | copy its name, where it comes from: its type and its content come from the model |
| a connection | edit, check, add tables, remove (MG-REQ-1482) |

The tree of the editor has its own, shorter menu (MG-REQ-1408.2).

1. MG-REQ-1473.1: a column of raw offers what is done with its personal data, each choice in one line with an
   example of what is kept: keep it as it is, replace it by a code, do not keep it, or it is not
   personal (MG-REQ-1031). The action proposed comes first. One that keeps the value or says that it is not
   personal has the reason already written, which can be changed. Any column can be marked, also one that
   the detector did not see. Several columns are decided at once;
2. MG-REQ-1473.2: a column that waits has a lock and "not saved yet: it looks personal" in place of its
   values. Waiting is not an error nor an incident to close: it blocks nothing, and Home does not show it
   as a problem;
3. MG-REQ-1473.3: a column of a loaded table can also be made its key, after Mergus checks that it has no
   NULL and no repeated value, and its type can be changed. The choices that such a column does not
   admit (MG-REQ-1031.4) are shown off, with why;
4. MG-REQ-1473.4: "Create a model" and "Publish as it is" leave the table as it was. From phase 0.12 the first
   opens the new model in the editor; in phase 0.11 it gives the command that makes it (MG-REQ-1460.3);
5. MG-REQ-1473.5: a choice writes the source file (MG-REQ-1434), shows the lines it wrote, and loads that
   table again whole, so that the column is complete from the first row. When the values were already kept
   and must not be, it says until when the older versions keep them (MG-REQ-0545);
6. MG-REQ-1473.6: a connection is edited in a panel beside the tree, which leaves what is open as it is:
   its name on the screen, its address or file, its tables and how each is
   loaded. The password is never shown: it is kept, or written again. Nothing is saved before the new
   connection answers (MG-REQ-1459.3), and the tables already loaded stay as they are until the next load.

- Kind: behavior
- Verify: test `mg_req_1473_column_decided_from_its_menu`
- Depends: MG-REQ-1466, MG-REQ-1031, MG-REQ-0406, MG-REQ-1434
- Decision: 0173, 0185

### MG-REQ-1474 · What others will see is said, the rest is not

Mergus MUST do in silence what only the person sees, and say in plain words, once and at the moment it is
decided, what others will see. Nobody chooses an environment to begin to work:

1. MG-REQ-1474.1: what is created or changed is the person's draft, whatever the environment at the top. Its line of
   state says "Draft: only you see it", and nothing leaves it before a button that publishes;
2. MG-REQ-1474.2: that button says who will see the result. In a project with `prod` alone it is "Publish", with
   one line, "everyone who uses these data will see it", and the word environment appears nowhere on the screen;
3. MG-REQ-1474.3: when the project has an environment to review, any that is neither `prod` nor `dev-*`, the button names
   it ("Publish in staging"), and once published there the page offers "Move to production", which is
   `promote` (MG-REQ-1445.3; in phase 0.11 it gives the command). With several, the one used last.
   Publishing straight to production is under "⋯" and is confirmed;
4. MG-REQ-1474.4: the environment at the top (MG-REQ-1442.1) is there only when the project has more than one. It
   changes what is looked at, and says so; it moves no draft and is not where a button publishes;
5. MG-REQ-1474.5: a project gains an environment only when somebody adds it. No screen asks a person who has
   only `prod` to have another.

- Kind: behavior
- Verify: test `mg_req_1474_publishing_says_who_will_see_it`
- Depends: MG-REQ-1442, MG-REQ-1206, MG-REQ-1451
- Decision: 0174

### MG-REQ-1476 · A copy is saved and opened from Settings

Standalone, Settings MUST offer "Save a copy" and "Open a copy", which do what `mergus backup --file` and
`mergus import` do (MG-REQ-1557, MG-REQ-1558), with no other option than theirs:

1. MG-REQ-1476.1: "Save a copy" asks what to take, "Everything" or "Only the models", and where, shows the
   size before it starts, and then the key once, with a way to copy it and the words "without this key the
   copy cannot be opened".
2. MG-REQ-1476.2: "Open a copy" is offered where the project is empty, and on the first page of a new
   installation (MG-REQ-1461). It shows what the copy brings and what is missing before anything changes.
3. MG-REQ-1476.3: a project that waits to be activated says so on Home, with what is missing and the
   button "Activate", which reminds to pause the Mergus it came from.
4. MG-REQ-1476.4: inside a host none of the two is shown, because the installation makes the copies.

- Kind: behavior
- Verify: test `mg_req_1476_copy_saved_and_opened_from_settings`
- Phase: 0.13
- Depends: MG-REQ-1447, MG-REQ-1557, MG-REQ-1558
- Decision: 0175
