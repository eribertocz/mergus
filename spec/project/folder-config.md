---
id: project-folder-config
title: Folder mergus.toml, model options and precedence
crate: mergus-project
phase: "0.2"
status: draft
depends_on: [project-project-toml]
---

# Folder configuration

A folder under `models/`, and `models/` itself, MAY contain a `mergus.toml` configuring the
models of that folder and its subfolders; `models/mergus.toml` holds the outermost `[all]`. A folder whose models need nothing special has no such file.

```toml
[all]                       # every model in this folder and below
fresh = "6 hours"

[all.checks]
not_null = ["*_id"]

[fact_sales]                # the model models/.../fact_sales.sql
refresh = "incremental"
partition_by = "date_trunc('month', date)"
lookback = 3
```

## 1. Model options

| Option | Type | Default | Meaning | Defined in |
|---|---|---|---|---|
| `publish` | string or `false` | from path | Published name, or `false` to stop publishing | `publish/` |
| `refresh` | `full` \| `incremental` \| `history` | `full` | How the table is rebuilt | `model/` |
| `key` | string or list | none | Business key | `model/` |
| `partition_by` | `"date_trunc('<grain>', <column>)"` (MG-REQ-0658) | none | Period column and grain | `model/` |
| `partitioned_by` | list of strings | from `partition_by` | Partition columns of the files (phase 0.12) | `model/layout.md` |
| `order_by` | list of strings | from `partition_by` | Order of the rows in the files (phase 0.12) | `model/layout.md` |
| `lookback` | integer ≥ 0 | 0 | Periods recomputed each run | `model/refresh.md` |
| `by`, `deletes` | see history | — | Change detection and deletes of `history` | `model/history.md` |
| `fresh` | duration | none | Freshness target of a gold table | `run/scheduling.md` |
| `wall_time` | duration | none | Longest time the model's step may take (phase 0.8) | MG-REQ-0739 |
| `checks` | list of strings | `[]` | Tests | `quality/` |
| `materialize` | boolean | `false` | Store an intermediate table | `model/refresh.md` |
| `nondeterministic` | list of strings | `[]` | Declared non-deterministic operations | `model/engines.md` |
| `output` | `"locked"` | none | Output must match `contracts/<model>.json` | `quality/` |
| `pii` | table | none | PII exceptions in gold | `security/` |
| `owner` | string | none | Responsible person or team | MG-REQ-0183 |
| `catalog` | `"intermediate"` \| `"gold"` | `"intermediate"` | Where the table of the model lives (phase 0.11) | MG-REQ-0389 |
| `schema` | string | `"main"` | Its schema in that catalog (phase 0.11) | MG-REQ-0389 |
| `name` | string | the file stem | The name as the person writes it (phase 0.11) | MG-REQ-0387 |
| `every` | duration | none | Not computed again before this time, when only its data changed (phase 0.11) | MG-REQ-0629 |
| `description` | string | none | One sentence that says what the model holds (phase 0.10) | MG-REQ-0386 |
| `tags` | list of strings | `[]` | Selection tags | `cli/` |
| `inputs` | table | deduced | Only for inputs that cannot be deduced | `model/` |
| `inherit` | boolean | `true` | `false` ignores `[all]` of parent folders | here |

### MG-REQ-0331 · Sections name existing models

Every section other than `[all]` MUST name a model file of the same folder. Any other section
MUST be an error suggesting the closest model name.

- Kind: behavior
- Verify: test `mg_req_0331_section_for_missing_model_rejected`

### MG-REQ-0332 · Precedence

The effective value of an option MUST be taken from the first source that sets it, in this
order: the model's section; `[all]` of its folder; `[all]` of each parent folder up to and
including `models/`, nearest first; the folder convention; the default.

- Kind: behavior
- Verify: test `mg_req_0332_option_precedence`

### MG-REQ-0333 · Lists add up

List options (`checks`, `tags`) MUST be the union of every level, in precedence order,
without duplicates. Other options are replaced by the more specific level.

- Kind: behavior
- Verify: test `mg_req_0333_list_options_accumulate`

### MG-REQ-0334 · Opting out of inheritance

With `inherit = false` in a model section, the parent folders' `[all]` MUST be ignored for
that model; its own folder's `[all]` still applies.

- Kind: behavior
- Verify: test `mg_req_0334_inherit_false_skips_parents`

### MG-REQ-0335 · Every value has a known origin

For every effective option of a model, Mergus MUST record which file and line set it, or
that it is a convention or default. `mergus explain <model>` shows it (`project/tools.md`).

- Kind: behavior
- Verify: test `mg_req_0335_origin_recorded_for_each_value`

### MG-REQ-0366 · Option values in phase 0.2

In phase 0.2 the folder schema MUST accept exactly these options and values; `pii`, `by`,
`deletes` and `inputs` join it with the phases that define their content:

1. MG-REQ-0366.1: `publish`: `false`, or a string `gold.<schema>.<table>`, both names of
   MG-REQ-0305;
2. MG-REQ-0366.2: `refresh`: `full`, `incremental` or `history`;
3. MG-REQ-0366.3: `key`: a name of MG-REQ-0305, or a non-empty list of them;
4. MG-REQ-0366.4: `partition_by`: `<column>:<grain>`, the column a name of MG-REQ-0305 and the
   grain one of `day`, `week`, `month`, `quarter` and `year`; from phase 0.9 also the form of
   MG-REQ-0658, and from phase 0.11 that one alone;
5. MG-REQ-0366.5: `lookback`: an integer from 0; `fresh`: a duration, a positive integer
   followed by `m`, `h` or `d`, such as `6h`; from phase 0.9 the form of MG-REQ-0384, and this
   one is deprecated until phase 0.11 removes it; `wall_time`: a duration in the form of MG-REQ-0718.1 (phase 0.8), and from phase 0.9 of
   MG-REQ-0384.1, the older one removed in phase 0.11 too;
6. MG-REQ-0366.6: `checks` (from phase 0.9 also the tables of MG-REQ-0806) and `nondeterministic`: lists of non-empty strings; `tags`: a list
   of names of MG-REQ-0305; `owner`: a non-empty string; `materialize`: a boolean; `output`:
   `"locked"`;
7. MG-REQ-0366.7: `inherit`: a boolean, in a model table only, not in `[all]`.

- Kind: behavior
- Verify: test `mg_req_0366_option_values_validated`
- Decision: 0019

### MG-REQ-0367 · Shape of an origin

The origin of MG-REQ-0335 MUST be one of: `file` and `line`, the path of the `mergus.toml`
relative to the project root with `/` and the 1-based line of the key; `convention`, for a
value taken from the folder (`publish` of MG-REQ-0304); or `default`, for the default of
section 1. A list option has one origin per item.

- Kind: behavior
- Verify: test `mg_req_0367_origin_shape`
- Depends: MG-REQ-0335
- Decision: 0019

### MG-REQ-0386 · A model says what it holds

The option `description` of a model section MUST be one sentence of 1 to 200 characters in plain
words, in the language of the project's people:

1. MG-REQ-0386.1: it is accepted only in a model section, not in `[all]`, from phase 0.10.
2. MG-REQ-0386.2: it is shown wherever the model is (MG-REQ-1449.1), and is in the results of the commands
   that describe a model. It never changes a fingerprint, a definition hash or what runs.
3. MG-REQ-0386.3: without it the UI writes a sentence from the columns by a template (MG-REQ-1425), and
   validation says nothing.

- Kind: behavior
- Verify: test `mg_req_0386_description_shown_and_never_recomputes`
- Depends: MG-REQ-0711
- Phase: 0.10
- Decision: 0171
