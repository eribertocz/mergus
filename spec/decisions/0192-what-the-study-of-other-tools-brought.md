# 0192 · What the study of other tools brought

- Status: accepted
- Date: 2026-12-27
- Amends: 0171
- Rules: none yet; each feature gets its rules before its phase starts

## Context
The owner asked on 2026-12-26 to study the leading ETL and ELT tools, keep what they do well, and do in an easy way what they do not. Each idea was
shown to the owner one by one, and approved as below. The complaints found come mostly from blogs and review sites, not from measurements.

## Decision
1. Phase 0.11. A column that disappeared beside one that appeared is shown with sample values, and the person says whether it is the same one.
   Mergus never assumes it.
2. Phase 0.11. Mergus offers a check where it sees that no value of a column repeats, or that none is empty, shows examples, and writes it in the
   configuration on a yes. It cannot know what a column means, asks nothing of amounts and dates nor of few rows, and a check refused is turned on by
   hand in the page of the table.
3. Phase 0.11. A few frequent actions from a column: trim, change case, replace a text, change the type, fill or drop empty values, drop repeated rows,
   and a column of one's own written in DuckDB SQL. In a SQL model the text is written in the query; in Python the code is shown, in DuckDB or Polars
   as the file imports, to copy or to insert at the cursor. Nothing is a hidden step. It reopens 0171 only this far.
4. Phase 0.11. A summary of all the columns of a result, computed by DuckDB over all rows; a column labelled `pii` shows type and empty values.
5. Phase 0.12. A failed or missed run gives a notification on the computer, on by default.
6. Phase 0.12. Backups run by themselves once a day when something changed, or on the days chosen, or by hand, or not at all; they are verified,
   made before an upgrade, and the last ones are kept, seven by default.
7. Phase 0.13. The rows that fail a check can be set aside, by the person's choice, to publish the rest, with their count and sum always shown; they
   return when corrected. It was planned for 1.2.
8. Phase 0.13. A total that changed is explained by the rows added, removed and changed, apart from a change of the model.

## Alternatives
- A file of a result kept up to date in a folder: delivering results to people belongs to Ceyx.

## Consequences
Phases 0.11 to 0.13 grow, and their dates are computed again when their rules are written.
