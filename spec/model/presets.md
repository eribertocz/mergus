---
id: model-presets
title: Preset functions, the same in DuckDB and Polars
crate: mergus-project
phase: "0.12"
status: draft
depends_on: [model-reuse, model-python]
---

# Preset functions

Mergus ships functions that people write again and again, some tedious, some easy. Each has
two forms with the same name and the same arguments: a DuckDB macro and a Python function
that returns a Polars expression. A preset is copied into the project the first time it is
used, and from then on it is the project's file: the user keeps it, edits it, restores it,
or writes their own instead. Nothing of Mergus is imported or loaded besides the project's
files.

| Function | Gives | With `2026-12-16` |
|---|---|---|
| `month_start(d, months := 0)` | First day of the month of `d` moved by `months` | `month_start(d, -2)` is `2026-10-01` |
| `month_end(d, months := 0)` | Last day of that month | `month_end(d, -2)` is `2026-10-31` |
| `quarter_start(d, quarters := 0)` | First day of the quarter moved by `quarters` | `quarter_start(d, -1)` is `2026-07-01` |
| `quarter_end(d, quarters := 0)` | Last day of that quarter | `quarter_end(d, -1)` is `2026-09-30` |
| `year_start(d, years := 0)` | First day of the year moved by `years` | `year_start(d, -1)` is `2025-01-01` |
| `year_end(d, years := 0)` | Last day of that year | `year_end(d, -1)` is `2025-12-31` |
| `week_start(d, weeks := 0)` | Monday of the ISO week moved by `weeks` | `week_start(d)` is `2026-12-14` |
| `week_end(d, weeks := 0)` | Sunday of that week | `week_end(d)` is `2026-12-20` |
| `fiscal_year(d, first_month)` | The fiscal year, named by the year it ends | `fiscal_year(d, 4)` is `2027` |
| `age_years(birth, on_date)` | Whole years from `birth` to `on_date`; `NULL` when `birth` is later | `age_years(DATE '1990-12-17', d)` is `35` |
| `workdays_between(first_day, last_day)` | Days Monday to Friday, both ends included; `0` when `first_day` is later | 14 to 20 December is `5` |
| `title_case(s)` | Lower case with the first letter of each word raised | `ana-maría o'brien` is `Ana-María O'Brien` |
| `clean_spaces(s)` | Blanks at both ends removed, runs of blanks made one space | `'  a   b '` is `'a b'` |
| `blank_to_null(s)` | `NULL` when the text is empty or only blanks, else the trimmed text | `'   '` is `NULL` |
| `only_digits(s)` | The digits of the text | `+51 (999) 123-456` is `51999123456` |
| `safe_div(a, b)` | `a / b`, or `NULL` when `b` is 0 | `safe_div(10, 0)` is `NULL` |
| `pct_change(new_value, old_value)` | `(new - old) / old`, or `NULL` when `old` is 0 | `pct_change(120, 100)` is `0.2` |

A blank is a space, a tab, a carriage return or a line feed. Every function gives `NULL`
when an argument is `NULL`. Holidays are not known to `workdays_between`; they belong in a
table of the project.

### MG-REQ-0690 · Preset functions are copied into the project

Mergus MUST carry the preset functions of the table above, each as a DuckDB macro and as a
Python function. A preset MUST exist in a project only as text in `functions/sql/mergus.sql` or in
`functions/python/mergus.py`, written there the first time it is used:

1. MG-REQ-0690.1: the runtime offers the operations `add` and `restore` of a preset, in one
   language or in both. `add` appends the preset's text to the file of its language,
   creating the file with the header of MG-REQ-0691, and does nothing when the file already
   defines that name. `restore` replaces the definition of that name with the preset text
   and leaves the rest of the file as written. `mergus preset add <name>`,
   `mergus preset restore <name>` and `mergus preset ls` are their commands; `add` and
   `restore` take `--sql` or `--py`, and both when neither is given. `ls` lists each preset
   with its state in each language: `absent`, `preset` or `edited`, and with `--json` emits
   the same as events.
2. MG-REQ-0690.2: both files are ordinary project files: `functions/sql/mergus.sql` follows
   MG-REQ-0641 to MG-REQ-0644, and `functions/python/mergus.py` follows MG-REQ-0618 and MG-REQ-0687, and
   is imported as `mergus`. Mergus writes no other file of `functions/`, and never
   removes a definition.
3. MG-REQ-0690.3: nothing is loaded unless a project file defines it. A `.sql` model that
   calls a preset the project does not define gets the unresolved-function error with the
   fix `mergus preset add <name> --sql`; a `.py` model that imports one gets the import error
   with the fix `mergus preset add <name> --py`.
4. MG-REQ-0690.4: a preset name defined in another file of `functions/sql/` is the clash of
   MG-REQ-0642.3, naming both files.
5. MG-REQ-0690.5: a new Mergus version never changes either file. `ls` shows `edited` for a
   definition that differs from the preset of the running version.

- Kind: behavior
- Verify: test `mg_req_0690_presets_copied_into_project`
- Decision: 0128, 0129

### MG-REQ-0691 · The text of the preset functions

The text Mergus writes MUST be exactly this, one definition per preset, in the order of the
table, each preceded by one blank line. `functions/sql/mergus.sql` starts with the line
`-- Preset functions of Mergus. This file is yours: edit it freely.` and `functions/python/mergus.py`
with the docstring, the import and the helper shown below, which `add` writes once:

```sql
CREATE OR REPLACE MACRO month_start(d DATE, months := 0) AS date_trunc('month', d + to_months(months))::DATE;
CREATE OR REPLACE MACRO month_end(d DATE, months := 0) AS last_day(d + to_months(months));
CREATE OR REPLACE MACRO quarter_start(d DATE, quarters := 0) AS date_trunc('quarter', d + to_months(3 * quarters))::DATE;
CREATE OR REPLACE MACRO quarter_end(d DATE, quarters := 0) AS last_day(date_trunc('quarter', d + to_months(3 * quarters)) + INTERVAL 2 MONTH);
CREATE OR REPLACE MACRO year_start(d DATE, years := 0) AS date_trunc('year', d + to_years(years))::DATE;
CREATE OR REPLACE MACRO year_end(d DATE, years := 0) AS (date_trunc('year', d + to_years(years)) + INTERVAL 1 YEAR - INTERVAL 1 DAY)::DATE;
CREATE OR REPLACE MACRO week_start(d DATE, weeks := 0) AS date_trunc('week', d + to_days(7 * weeks))::DATE;
CREATE OR REPLACE MACRO week_end(d DATE, weeks := 0) AS (date_trunc('week', d + to_days(7 * weeks)) + INTERVAL 6 DAY)::DATE;
CREATE OR REPLACE MACRO fiscal_year(d DATE, first_month) AS year(d) + CASE WHEN first_month > 1 AND month(d) >= first_month THEN 1 ELSE 0 END;
CREATE OR REPLACE MACRO age_years(birth DATE, on_date DATE) AS
    CASE WHEN birth <= on_date THEN date_part('year', age(on_date, birth)) END;
CREATE OR REPLACE MACRO workdays_between(first_day DATE, last_day DATE) AS (
    CASE WHEN first_day <= last_day THEN
        (last_day - first_day + 1) // 7 * 5
        + greatest(least(isodow(first_day) - 1 + (last_day - first_day + 1) % 7, 5) - least(isodow(first_day) - 1, 5), 0)
        + greatest(least(isodow(first_day) - 1 + (last_day - first_day + 1) % 7 - 7, 5), 0)
    WHEN first_day > last_day THEN 0 END
);
CREATE OR REPLACE MACRO title_case(s) AS (
    array_to_string(list_transform(regexp_extract_all(lower(trim(s, E' \t\n\r')), '[^ \t\n\r\-'']+|[ \t\n\r\-'']+'), lambda w: upper(w[1]) || w[2:]), '')
);
CREATE OR REPLACE MACRO clean_spaces(s) AS regexp_replace(trim(s, E' \t\n\r'), '[ \t\n\r]+', ' ', 'g');
CREATE OR REPLACE MACRO blank_to_null(s) AS nullif(trim(s, E' \t\n\r'), '');
CREATE OR REPLACE MACRO only_digits(s) AS regexp_replace(s, '[^0-9]', '', 'g');
CREATE OR REPLACE MACRO safe_div(a, b) AS CASE WHEN b = 0 THEN NULL ELSE a / b END;
CREATE OR REPLACE MACRO pct_change(new_value, old_value) AS CASE WHEN old_value = 0 THEN NULL ELSE (new_value - old_value) / old_value END;
```

```python
"""Preset functions of Mergus. This file is yours: edit it freely."""
import polars as pl

_BLANKS = " \t\n\r"


def _e(value) -> pl.Expr:
    return value if isinstance(value, pl.Expr) else pl.lit(value)


def month_start(d, months: int = 0) -> pl.Expr:
    return _e(d).dt.offset_by(f"{months}mo").dt.month_start()


def month_end(d, months: int = 0) -> pl.Expr:
    return _e(d).dt.offset_by(f"{months}mo").dt.month_end()


def quarter_start(d, quarters: int = 0) -> pl.Expr:
    return _e(d).dt.offset_by(f"{3 * quarters}mo").dt.truncate("1q")


def quarter_end(d, quarters: int = 0) -> pl.Expr:
    return quarter_start(d, quarters).dt.offset_by("2mo").dt.month_end()


def year_start(d, years: int = 0) -> pl.Expr:
    return _e(d).dt.offset_by(f"{years}y").dt.truncate("1y")


def year_end(d, years: int = 0) -> pl.Expr:
    return year_start(d, years).dt.offset_by("11mo").dt.month_end()


def week_start(d, weeks: int = 0) -> pl.Expr:
    return _e(d).dt.offset_by(f"{weeks}w").dt.truncate("1w")


def week_end(d, weeks: int = 0) -> pl.Expr:
    return week_start(d, weeks).dt.offset_by("6d")


def fiscal_year(d, first_month: int) -> pl.Expr:
    e = _e(d)
    later = (e.dt.month() >= first_month) & (first_month > 1)
    return e.dt.year() + later.cast(pl.Int32)


def age_years(birth, on_date) -> pl.Expr:
    b, o = _e(birth), _e(on_date)
    before = (o.dt.month() < b.dt.month()) | (
        (o.dt.month() == b.dt.month()) & (o.dt.day() < b.dt.day())
    )
    years = (o.dt.year() - b.dt.year() - before.cast(pl.Int32)).cast(pl.Int64)
    return pl.when(b <= o).then(years)


def workdays_between(first_day, last_day) -> pl.Expr:
    first, last = _e(first_day), _e(last_day)
    days = (last - first).dt.total_days() + 1
    start = first.dt.weekday().cast(pl.Int64) - 1
    rest = days % 7
    count = (
        days // 7 * 5
        + (pl.min_horizontal(start + rest, 5) - pl.min_horizontal(start, 5)).clip(lower_bound=0)
        + pl.min_horizontal(start + rest - 7, 5).clip(lower_bound=0)
    )
    return pl.when(first <= last).then(count).when(first > last).then(0)


def title_case(s) -> pl.Expr:
    words = _e(s).str.strip_chars(_BLANKS).str.to_lowercase().str.extract_all(
        r"[^ \t\n\r\-']+|[ \t\n\r\-']+"
    )
    return words.list.eval(
        pl.element().str.slice(0, 1).str.to_uppercase() + pl.element().str.slice(1)
    ).list.join("")


def clean_spaces(s) -> pl.Expr:
    return _e(s).str.strip_chars(_BLANKS).str.replace_all(r"[ \t\n\r]+", " ")


def blank_to_null(s) -> pl.Expr:
    text = _e(s).str.strip_chars(_BLANKS)
    return pl.when(text == "").then(None).otherwise(text)


def only_digits(s) -> pl.Expr:
    return _e(s).str.replace_all(r"[^0-9]", "")


def safe_div(a, b) -> pl.Expr:
    return pl.when(_e(b) == 0).then(None).otherwise(_e(a) / _e(b))


def pct_change(new_value, old_value) -> pl.Expr:
    return safe_div(_e(new_value) - _e(old_value), old_value)
```

- Kind: behavior
- Verify: test `mg_req_0691_preset_text_exact`
- Decision: 0129

### MG-REQ-0692 · The two forms of a preset agree

For every preset, the DuckDB form and the Polars form MUST give equal results on the same
values. The test MUST compute both forms on the same generated columns and compare every row:

1. MG-REQ-0692.1: the dates are at least 20,000 days drawn with a fixed seed between
   1990-01-01 and 2045-12-31, plus `NULL`, 29 February of a leap year, the last day of
   March, 31 December and 1 January; pairs of dates take both orders. The offsets are -13,
   -2, -1, 0, 1, 5 and 14, and `first_month` every month from 1 to 12.
2. MG-REQ-0692.2: the texts include the empty text, `NULL`, only blanks, tabs and line ends
   inside, runs of spaces, hyphens, apostrophes, accented letters, `ñ`, upper case words and
   digits with signs and brackets. The numbers include 0, `0.0`, negatives, fractions and
   `NULL`.
3. MG-REQ-0692.3: `workdays_between` is also compared with a count of the days, one by one,
   on at least 3,000 pairs.
4. MG-REQ-0692.4: the one known difference is `title_case` on letters whose case changes
   their length or their form between the two engines, such as `ß`, `İ` and ligatures such
   as `ﬁ`. The test excludes them, and the table above names them in the function's
   documentation that `ls` shows.
5. MG-REQ-0692.5: each example of the table above is also a test case of both forms.

- Kind: behavior
- Verify: test `mg_req_0692_preset_forms_agree`
- Decision: 0129
