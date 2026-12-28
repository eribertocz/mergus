---
id: ui-model-studio
title: Model Studio, the one page of a model, its editor and its publication
crate: none
phase: "0.10"
status: draft
depends_on: [ui-integration, ui-map, model-steps, model-reuse]
---

# Model Studio

A model has one page, reached from everywhere. It opens to look: the result, whole. The code is one
click away. Whoever writes models knows SQL or Python, so there is one editor with the whole code of
the model and no form in between.

```
look  ‹ name, state                    ⋯      edit  ‹ name, state          Publish  ⋯
      ✎ Edit │ rows, columns       search           tables of  │ code of the model
      the result of the model                       the project│ ▷ Run  ✎ Close editor │ rows
                                                               │ the result
```

### MG-REQ-1465 · One page for a model, and it opens to look

Every way to a model (map, search, Models, Data, Changes, an incident, a link) MUST open the same page,
and no other page shows a model:

1. MG-REQ-1465.1: it opens to look: the name, one line of state, and the last result over the whole
   height (MG-REQ-1460). No code, no tables of the project and no way to run are in sight.
2. MG-REQ-1465.2: in the bar over the rows, at the left, one button with icon and word shows the code: in
   phase 0.11 "View code", the whole file read only, with its path and a way to open it in the
   person's own editor; from phase 0.12 "Edit" (MG-REQ-1408). On a narrow screen it is fixed at the
   bottom. Ctrl+E (Cmd+E) does the same.
3. MG-REQ-1465.3: "⋯" holds the rest: see it on the map, see the stored table, download, open in another
   tool, history, settings of the model, file and keys.
4. MG-REQ-1465.4: "Back" returns to where the person came from, as it was.
5. MG-REQ-1465.5: a model whose last run failed says so in the line of state with the way out
   (MG-REQ-1446), and shows the last good result, named as such.

- Kind: behavior
- Verify: test `mg_req_1465_model_has_one_page_that_opens_to_look`
- Phase: 0.11
- Depends: MG-REQ-1442, MG-REQ-1460
- Decision: 0171

### MG-REQ-1408 · One editor with the whole code

From the page of MG-REQ-1465, "Edit" MUST open one editor that holds the whole code of the model, SQL
or Python, with no list of steps, no form and no text that is locked:

1. MG-REQ-1408.1: the code stands above, the result below, and between them a bar with "Run", "Close
   editor" and the rows. A model never run, a new one, or one whose code has an error opens here
   directly.
2. MG-REQ-1408.2: at the left, the tree of MG-REQ-1466 with the models of the project by layer, open by
   default, with the tables the model reads first. It is there to write this model and for nothing else.
   One click looks: it chooses a table and opens its columns with their types. A double click, Enter,
   a drag, or the "+" that appears beside the name on hover and focus writes the table or the column at the cursor,
   once, ready to run in the language of the model: its name, quoted when it
   needs it (MG-REQ-0388), in SQL and inside a query of Python; elsewhere in Python a table is the line that reads it. One undo takes it back.
   Its menu has four options: add to the code, see its rows, copy its name, and open it in Stored data.
   "Publish" on this page is always the open model; no other table is published, loaded or changed from here. The open
   model is listed and cannot be inserted. Ctrl+B hides the panel.
3. MG-REQ-1408.3: "Run" and Ctrl+Enter compute the model over all rows (MG-REQ-0680) without
   publishing. A faint play mark in the margin of each part (MG-REQ-0625) shows the rows of that part, in
   the same place, with its name.
4. MG-REQ-1408.4: a change makes the result say that it is from before the change and the state say
   "changes not run". An error is shown in its line and under the code, with its fix; the last good
   result stays.
5. MG-REQ-1408.5: what is written is kept at once as a draft, without a button. "Close editor" goes back to
   looking, never asks and never loses anything; Escape does not close. Undo and redo reach back while the
   page is open.
6. MG-REQ-1408.6: a draft lives outside `models/`, in the work folder of the project, so that no run
   and no schedule reads it. A draft that reads a model with its own draft reads that draft, and
   the page says so. A run of drafts changes no published table and no state of a run.
7. MG-REQ-1408.7: "Settings of the model" changes its engine: the code starts again from the template
   of the other engine with the old text as a comment, after saying so. Mergus never translates code.
8. MG-REQ-1408.8: every request that saves follows MG-REQ-1434, and publishing MG-REQ-1405.

- Kind: behavior
- Verify: test `mg_req_1408_model_code_edited_whole`
- Phase: 0.12
- Depends: MG-REQ-0377, MG-REQ-0680, MG-REQ-1434, MG-REQ-1465
- Decision: 0106, 0128, 0171, 0187

### MG-REQ-1477 · The output of a Python model is seen in the editor

In a `.py` model the editor MUST show which line is the output, and leave the code to who writes it:

1. MG-REQ-1477.1: a grey "→ output" stands after the last line, outside the text, and follows it while the
   person writes. On hover and focus it says: "This is the output of the model. Mergus computes it when it
   runs, you do not need `.collect()`. If you write it, it is respected."
2. MG-REQ-1477.2: when the last line is no table (MG-REQ-0622.3), the place of the rows says what it is and its
   line, and shows no row, not even the earlier ones. One button, "Use <variable> as output", writes that
   name on a new last line; it is offered only when there is such a variable, and nothing is written without it.
3. MG-REQ-1477.3: after a run, one line gives the rows, the time and the memory, for models of both languages,
   and no advice.
4. MG-REQ-1477.4: what `print` wrote is under the rows, closed, as "Messages (n)" (MG-REQ-0625.3).
5. MG-REQ-1477.5: a "?" beside "Run" opens a short help, the only one: how a table is read; that the last line is any object that
   becomes Arrow, at once or in batches, such as a table of DuckDB, Polars, PyArrow or pandas; the connections there
   are (MG-REQ-0621.5); what to do from lazy Polars back to SQL (MG-REQ-0621.7); `files/`; and
   what this Python needs at least, `duckdb` and `pyarrow`, each with whether it is there, and that any other library is the
   choice of the person, who installs them all. Nobody needs the help to begin.

- Kind: behavior
- Verify: test `mg_req_1477_output_of_a_python_model_is_seen`
- Phase: 0.12
- Depends: MG-REQ-1408, MG-REQ-0622, MG-REQ-0623, MG-REQ-0625
- Decision: 0176, 0187

### MG-REQ-1428 · Quick actions write one DuckDB step

- Status: retired
- Reason: whoever writes a model knows SQL or Python, and the forms stood in the way: the editor
  holds the whole code (MG-REQ-1408). Retired before any release had it. Decision 0171.
- Kind: behavior
- Verify: test `mg_req_1428_quick_actions_write_one_duckdb_step`
- Decision: 0128, 0129

### MG-REQ-1429 · Preset functions and parameters in the editor

The editor MUST show, on demand, what the code can use besides its tables:

1. MG-REQ-1429.1: a list of the preset functions (`model/presets.md`) with their state in
   each language (MG-REQ-0690.1), the text of each, its example, and the actions `add` and
   `restore` of MG-REQ-1405; and the project's own macros and `lib` functions.
2. MG-REQ-1429.2: a list of the parameters of MG-REQ-0698, the run parameters apart from the
   project's, each with its type, its value, its origin and, for a run parameter, its
   description.
3. MG-REQ-1429.3: while the person types, the editor offers the tables, columns, functions and, after `$`
   in DuckDB SQL, the parameters the model may use, each with its type.
4. MG-REQ-1429.4: a result names the values of the parameters it was computed with, when there are any, and lets
   the person compute it again with another value of a project parameter, as `--param` does
   (MG-REQ-0697), without saving or publishing it.

- Kind: behavior
- Verify: test `mg_req_1429_presets_and_parameters_in_the_editor`
- Phase: 0.12
- Decision: 0128, 0129, 0171
- Depends: MG-REQ-0690, MG-REQ-0697, MG-REQ-0698

### MG-REQ-1454 · The result is looked at, over all the rows

The table of a result MUST only be looked at: it sorts, filters, searches, hides and pins columns and
copies cells, and never writes code by itself:

1. MG-REQ-1454.1: the profile of a column is closed. Opened from its header it gives the number of empty
   values, a histogram of nine bars, and one line: the range of a number or date, the number of
   distinct values of a text, or "no repeats", computed by DuckDB over all the rows and never over a
   sample.
2. MG-REQ-1454.2: when the profile takes over 2 seconds it goes on in the background and can be
   stopped; what is not computed is shown as "calculating", never as zero.
3. MG-REQ-1454.3: a column labelled `pii` shows only its type and its number of empty values
   (MG-REQ-1404).
4. MG-REQ-1454.4: "Copy as SQL" gives the text of the filters and order in use, to paste in the code.
   "Watch this column" opens the tests that fit it (MG-REQ-0801) and writes the chosen one in the
   configuration of the model.
5. MG-REQ-1454.5: when a join gives more rows than the table on its left, the result says so once, with how
   many and an example key.

- Kind: behavior
- Verify: test `mg_req_1454_result_looked_at_over_all_rows`
- Phase: 0.12
- Depends: MG-REQ-0801, MG-REQ-1404, MG-REQ-1460
- Decision: 0144, 0171

### MG-REQ-1467 · Publishing is one decision, for what goes out

"Publish" MUST put in gold, in the environment its button names (MG-REQ-1474), exactly what the person ran and saw, and appear only where it means something:

1. MG-REQ-1467.1: it is one button for the whole project: it takes every change that ran well over all rows, computes only what
   changed in its code, its data or a table it reads, and says before how many tables it computes and how many it does not. A comment changes nothing (MG-REQ-0678).
   A draft that did not run well is named and stays a draft; when a table that goes out reads it, nothing goes out.
   The page of a model has also "Publish only this one": it takes the changes that the model reads, and computes the tables that
   read it, so that no two tables disagree; it names them before.
2. MG-REQ-1467.2: it asks for no place: each model goes to the store of its folder (MG-REQ-0389). What is not in gold is seen by no report.
3. MG-REQ-1467.3: before it acts it shows, for each table that goes out, the rows and the totals of its number columns
   before and after, the models and gold columns that use what changed (MG-REQ-1450.4), and
   MG-REQ-1423 when it applies.
4. MG-REQ-1467.4: it takes the drafts the table reads and recomputes the other gold tables they feed. All of
   it is published or nothing is: with a failure `models/` and gold stay as they were, and
   the drafts are kept.
5. MG-REQ-1467.5: the section Changes lists every model with changes, groups those that share one, and
   lets a person leave a group for later. Its number counts the changed models.
6. MG-REQ-1467.6: the state of a model tells apart what is published ("published, today 06:00") from
   what is not yet ("changes to publish", "changes not run"), and the last run from both.
7. MG-REQ-1467.7: publishing tells the history of the model who edited the draft and who published it
   (MG-REQ-1475).

- Kind: behavior
- Verify: test `mg_req_1467_what_ran_is_what_is_published`
- Phase: 0.12
- Depends: MG-REQ-1408, MG-REQ-1423, MG-REQ-1450
- Decision: 0171, 0196

### MG-REQ-1483 · A draft brings nothing into raw

While a model is a draft, nothing it reads MUST enter raw, be it from a database, a file or an API:

1. MG-REQ-1483.1: a table that raw holds already is read from raw. Any other table of a connection that the code names is brought into
   a store of the draft: a DuckLake of its own with encrypted Parquet files, as raw, under the cache folder of the user
   (MG-REQ-1205.1) and never in the project. The code is the same before and after publishing.
2. MG-REQ-1483.2: before the first time, "Run" says how many rows each table has, by the estimate of its source, and how
   large it is. For more than one million rows it offers a part, the last ones when a column gives the order; the result then says
   that it is of a part. An API gives what its answer gives, and a file is read whole.
3. MG-REQ-1483.3: later runs read the same copy and ask the source for nothing. "Fetch again" renews it, with its date in sight.
4. MG-REQ-1483.4: columns of personal data are held as raw would hold them (MG-REQ-1031): one that waits for a decision
   stops the draft no more than it stops raw, and is masked wherever rows are shown.
5. MG-REQ-1483.5: publishing loads those tables into raw from their source, never from the copy, whole and with the
   configuration of any load, computes the model on them, and shows the rows and totals before and after
   (MG-REQ-1467.3), because they may move. Then the copy is deleted.
6. MG-REQ-1483.6: discarding the draft deletes its copy at once. Settings says the size of the copies, and
   one of a draft not opened for 30 days is deleted, after which the draft fetches again.

- Kind: behavior
- Verify: test `mg_req_1483_draft_brings_nothing_into_raw`
- Phase: 0.12
- Depends: MG-REQ-0388, MG-REQ-1205, MG-REQ-1408, MG-REQ-1467
- Decision: 0187

### MG-REQ-1468 · Models are made and arranged from the map

The map and the section Models MUST let a person make a model, and Models lets them be arranged:

1. MG-REQ-1468.1: "New model" asks for its store, group and name (MG-REQ-1485), its engine, SQL or Python, and, if the person wants, the table it begins with, and opens the
   editor with code that runs. The arrows of the map come from the code alone: none is drawn by hand.
   A model that others read is not deleted, and they are named.
2. MG-REQ-1468.2: Models shows them by store and group (MG-REQ-0387), and a group is created and renamed there; one
   that holds models is not deleted.
3. MG-REQ-1468.3: moving a model to another group renames its table (MG-REQ-0387.4, MG-REQ-0389.4), and shows first which models change, which options it would gain or lose from the
   `mergus.toml` of each folder (MG-REQ-0332), and whether its table is computed again.
4. MG-REQ-1468.4: a model that many read and that takes long says once that storing its result
   (`materialize`, MG-REQ-0656) would save time, with how much. The person decides.

- Kind: behavior
- Verify: test `mg_req_1468_models_and_layers_arranged_from_the_map`
- Phase: 0.12
- Depends: MG-REQ-0332, MG-REQ-0656, MG-REQ-1448
- Decision: 0171, 0187, 0196

### MG-REQ-1475 · Who made a model and who changed it

Mergus MUST know, for every model, when it was made, each change of its code and who made it, and never
name a person it does not know:

1. MG-REQ-1475.1: when a `run` or a publication reads a model whose text is not the last one known, it
   keeps the text and appends one entry of action `model_change` to the audit log (MG-REQ-1054.1): the
   model, whether it was made, changed, moved or removed, the SHA-256 of the text before and after, and the
   `actor` of the command. Nothing is written for each save or each key.
2. MG-REQ-1475.2: a change published from the page of the model also names who edited its draft. Any other
   change is "changed outside Mergus": the entry says who ran it, and that nobody knows who wrote it.
   Neither Git nor the owner of a file is taken as an answer. The commit is shown when it is known
   (MG-REQ-1209.3).
3. MG-REQ-1475.3: a model that is there the first time Mergus looks says "known since" and the date, and
   claims no maker. Line endings alone are no change. A moved model keeps its history (MG-REQ-0303).
4. MG-REQ-1475.4: each text is kept once in the ops directory, named by its SHA-256, private to the user
   as the audit log is, for as long as the log. `mergus audit verify` also checks that each text is there
   and matches its entry; a finding is `MG-1015`.
5. MG-REQ-1475.5: a record that cannot be written warns and never stops the run (MG-REQ-1102.5). The
   history changes no fingerprint, so that it computes nothing again.
6. MG-REQ-1475.6: the page of the model shows one line, "Made by … · last change by …, when", and under
   "⋯", "History": the versions with who edited, who published and when, the lines that changed between
   two of them, and a way to bring one back as a draft. `mergus audit model <name> [--json]` gives the
   same.
7. MG-REQ-1475.7: the person is the one the host signed in (MG-REQ-1409), or else the account of the
   computer (MG-REQ-1108). "History" says once which of the two it is, because an account can be shared.

- Kind: behavior
- Verify: test `mg_req_1475_model_history_names_who_is_known`
- Phase: 0.12
- Depends: MG-REQ-1054, MG-REQ-1108, MG-REQ-1409, MG-REQ-1467
- Decision: 0175

### MG-REQ-1484 · A draft may look at an earlier version of the data

"Run" in the editor MUST read the last load of raw and the last publication of gold, and MAY read an earlier version, which is
never published:

1. MG-REQ-1484.1: "Data from", above the editor, offers the versions that are still kept, each by its date, and the
   latest is chosen. The code may ask for one table with DuckDB's own `AT (TIMESTAMP => …)` or `AT (VERSION => …)`.
2. MG-REQ-1484.2: with "Data from", every table is read as it was at that time, and the result says the date. A version that is
   gone is an error that gives the oldest one kept.
3. MG-REQ-1484.3: while an earlier version is in use, "Publish" is off, with the line "You are using data of <date>" and, beside
   it, "Use the latest version", which turns it on. An `AT` in the code is shown by its line, for the person to remove.
4. MG-REQ-1484.4: `validate`, `run` and `promote` refuse a model with `AT`, with the next free `MG-14xx` code, exit code 1
   and the line: its version would be deleted one day, and until then its table would stay still without a word.
5. MG-REQ-1484.5: the explorer shows each table once. Its versions are in its page, each with its date, its rows and who
   or what published it, and open as MG-REQ-1422 says.

- Kind: behavior
- Verify: test `mg_req_1484_draft_reads_an_earlier_version`
- Phase: 0.12
- Depends: MG-REQ-1408, MG-REQ-1422, MG-REQ-1467, MG-REQ-1483
- Decision: 0194
