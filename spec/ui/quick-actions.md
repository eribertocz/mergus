---
id: ui-quick-actions
title: Quick actions of the step editor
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
| Rows | Filter rows | `WHERE <condition>` |
| Rows | Remove duplicates | `SELECT DISTINCT *`, `DISTINCT ON (...)`, or `QUALIFY row_number() OVER (PARTITION BY ... ORDER BY ...) = 1` |
| Rows | Remove or replace nulls | `WHERE a IS NOT NULL`, or `REPLACE (coalesce(a, <value>) AS a)` |
| Values and text | Replace values | `REPLACE (CASE WHEN a = <old> THEN <new> ELSE a END AS a)` |
| Values and text | Clean text | `trim`, `upper`, `lower`, `title_case` (MG-REQ-0690.6) |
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
2. MG-REQ-1428.2: the text an action writes is a query DuckDB runs with no macro and no
   function of Mergus, except `title_case`, which is the project's macro of MG-REQ-0690. The
   UI adds that macro to the project, in the same action, when the project does not define
   it.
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
   would clash.
6. MG-REQ-1428.6: an action never changes a value the user did not ask to change, and the
   UI offers no action outside the table.

- Kind: behavior
- Verify: test `mg_req_1428_quick_actions_write_one_duckdb_step`
- Decision: 0128
- Depends: MG-REQ-0377, MG-REQ-0690, MG-REQ-1408

### MG-REQ-1429 · Preset macros in the UI

The UI MUST list the project's macros and the preset macros with their state
(MG-REQ-0690.1), show the text of each, and offer `add` and `restore` for a preset macro as
actions of MG-REQ-1405.

- Kind: behavior
- Verify: test `mg_req_1429_preset_macros_listed_and_restored`
- Decision: 0128
- Depends: MG-REQ-0690
