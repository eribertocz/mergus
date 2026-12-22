---
id: ui-quick-actions
title: Quick actions, preset functions and parameters in the step editor
crate: none
phase: "0.10"
status: draft
depends_on: [ui-integration, model-steps, model-reuse]
---

# Quick actions

A quick action is a form in the step editor that writes one DuckDB step for the user. The
list is closed and holds the transformations people use most; anything else is written as
SQL in a step, or in a Polars model. An action writes plain DuckDB SQL that the user can
read and edit afterwards: Mergus adds no syntax of its own.

| Group | Action | The step it writes uses |
|---|---|---|
| Columns | Choose or remove columns | `SELECT <columns>` or `SELECT * EXCLUDE (...)` |
| Columns | Rename a column | `SELECT * RENAME (a AS b)` |
| Columns | Reorder columns | `SELECT <columns in the new order>` |
| Columns | Change a type | `SELECT * REPLACE (CAST(a AS <type>) AS a)` |
| Rows | Filter rows | `WHERE <condition>`, with dates relative to `$run_date` through the date presets |
| Rows | Remove duplicates | `SELECT DISTINCT *`, `DISTINCT ON (...)`, or `QUALIFY row_number() OVER (PARTITION BY ... ORDER BY ...) = 1` |
| Rows | Remove or replace nulls | `WHERE a IS NOT NULL`, or `REPLACE (coalesce(a, <value>) AS a)` |
| Values and text | Replace values | `REPLACE (CASE WHEN a = <old> THEN <new> ELSE a END AS a)` |
| Values and text | Clean text | `trim`, `upper`, `lower`, and the presets `clean_spaces`, `blank_to_null`, `title_case` |
| Values and text | Split a column | `split_part(a, <separator>, <n>) AS <name>` |
| Values and text | Join columns | `concat_ws(<separator>, a, b) AS <name>` |
| New columns | Calculated column | `<expression> AS <name>` |
| New columns | Conditional column | `CASE WHEN ... THEN ... ELSE ... END AS <name>` |
| Tables | Join another table | `INNER`, `LEFT`, `FULL OUTER` or `ANTI JOIN ... ON` |

### MG-REQ-1428 · Quick actions write one DuckDB step

The step editor of a `.sql` model MUST offer exactly the actions of the table above, in its
five groups. Applying an action MUST add one step after the selected step, through the
operations of MG-REQ-0377, whose text is one DuckDB query that reads the selected step:

1. MG-REQ-1428.1: the form of an action offers only what exists: the columns of the step it
   reads with their types and, for a join, the raw tables, seeds and models of the project
   with their columns (MG-REQ-1408.8). The user types values and expressions, never a
   column or table name.
2. MG-REQ-1428.2: the text an action writes is a query DuckDB runs with no function of
   Mergus. The only names it uses besides DuckDB's are the preset functions of
   `model/presets.md`; the action adds the preset to `macros/mergus.sql` (MG-REQ-0690), in the
   same action, when the project does not define it.
3. MG-REQ-1428.3: every name is written quoted as DuckDB quotes identifiers and every value
   as a DuckDB literal of the column's type; the text is checked as any step is
   (MG-REQ-0674) before it is saved.
4. MG-REQ-1428.4: before the user applies an action, the UI shows the text it will write
   and the result of the new step on all rows (MG-REQ-0680). After it is applied, the step
   is an ordinary step: the user edits its SQL freely, and the UI does not open it again as
   a form.
5. MG-REQ-1428.5: "remove duplicates" asks which columns identify a row (all by default)
   and, when the user chooses to keep the latest row, the column that orders them. "Remove
   or replace nulls" and "replace values" change only the columns the user picks. A join
   asks for its kind and for the pairs of columns to match, and names the columns that
   would clash. "Filter rows" on a date column offers, besides a value, "up to the run date",
   "up to the end of the month", "of the month", "of the quarter" and "of the year", each N
   periods before the run date, N 0 or more; it writes `$run_date` or the date presets
   (`month_end($run_date, -N)`).
6. MG-REQ-1428.6: an action never changes a value the user did not ask to change, and the
   UI offers no action outside the table.

- Kind: behavior
- Verify: test `mg_req_1428_quick_actions_write_one_duckdb_step`
- Decision: 0128, 0129
- Depends: MG-REQ-0377, MG-REQ-0690, MG-REQ-1408

### MG-REQ-1429 · Preset functions and parameters in the editor

The editor MUST show what a step can use besides its inputs:

1. MG-REQ-1429.1: a list of the preset functions (`model/presets.md`) with their state in
   each language (MG-REQ-0690.1), the text of each, its example, and the actions `add` and
   `restore` of MG-REQ-1405; and the project's own macros and `lib` functions.
2. MG-REQ-1429.2: a list of the parameters of MG-REQ-0698, the run parameters apart from the
   project's, each with its type, its value, its origin and, for a run parameter, its
   description.
3. MG-REQ-1429.3: typing `$` in a DuckDB step offers the parameters the step may use, with
   their type and description.
4. MG-REQ-1429.4: the result of a step (MG-REQ-1408.6) names the values of the parameters it
   was computed with, and lets the user compute it again with another value of a project
   parameter, as `--param` does (MG-REQ-0697), without saving or publishing it.

- Kind: behavior
- Verify: test `mg_req_1429_presets_and_parameters_in_the_editor`
- Decision: 0128, 0129
- Depends: MG-REQ-0690, MG-REQ-0697, MG-REQ-0698

### MG-REQ-1454 · Each step shows what it did, over all the rows

The step editor MUST show, for the step chosen, its effect and the profile of its columns, both
computed by DuckDB over all the rows of the step and never over a sample:

1. MG-REQ-1454.1: each step of the list carries what it changed against the step before: rows added
   or removed, columns added or removed, or "no change".
2. MG-REQ-1454.2: the header of each column shows its name, its type, a small histogram of nine
   bars, the number of empty values, and one line: the range of a number or date, the number of
   distinct values of a text, or "no repeats".
3. MG-REQ-1454.3: a column added or changed by the step is marked with a color and a word.
4. MG-REQ-1454.4: the first rows appear first and the profile fills in after. When the profile takes
   over 2 seconds it goes on in the background and can be stopped; what is not computed is shown as
   "calculating", never as zero.
5. MG-REQ-1454.5: a column labelled `pii` shows only its type and its number of empty values
   (MG-REQ-1404).

- Kind: behavior
- Verify: test `mg_req_1454_steps_profiled_over_all_rows`
- Depends: MG-REQ-1428, MG-REQ-1404
- Decision: 0144
