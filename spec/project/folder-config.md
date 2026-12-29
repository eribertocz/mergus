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
From phase 0.10 it says only when and how a model runs (MG-REQ-0391); which table comes out is in the declaration of the model (`model/pauta.md`).

```toml
[all]                       # every model in this folder and below
fresh = "6 hours"

[sales_by_month]            # the model sales_by_month.model.yaml of this folder
every = "1 day"
order_by = ["month"]

[sales_by_month.warnings]
row_count_change = 20
```

## 1. Model options from phase 0.10

| Option | Type | Default | Meaning | Defined in |
|---|---|---|---|---|
| `fresh` | duration | none | Freshness target of a gold table | `run/scheduling.md` |
| `every` | duration | none | Not computed again before this time, when only its data changed | MG-REQ-0629 |
| `wall_time` | duration | none | Longest time the model may take | MG-REQ-0739 |
| `partitioned_by` | list of strings | from `parts` | Partition columns of the files (phase 0.13) | `model/layout.md` |
| `order_by` | list of strings | from `parts` | Order of the rows in the files (phase 0.13) | `model/layout.md` |
| `warnings` | table | none | `row_count_change` and `freshness`, which warn and never block | MG-REQ-0808 |
| `memory`, `run_alone` | size, boolean | none, `false` | Hints for the governor (phase 0.13) | MG-REQ-1505 |
| `inherit` | boolean | `true` | `false` ignores `[all]` of parent folders | here |

### MG-REQ-0391 · mergus.toml says when and how, never what

A folder `mergus.toml` MUST accept the options of the table above and no other, because everything that decides which table comes out is in the declaration of the model:

1. MG-REQ-0391.1: `partitioned_by`, `order_by` and `inherit` are of a model alone, not of `[all]`.
2. MG-REQ-0391.2: a former option that decided the table (`refresh`, `key`, `partition_by`, `lookback`, `by`, `deletes`, `checks`, `materialize`, `nondeterministic`, `output`, `pii`, `owner`, `description`, `tags`, `inputs`) is
   an unknown key, and its error names the field of the declaration that says it now, or that there is none.
3. MG-REQ-0391.3: durations are those of MG-REQ-0384.1. No option of this file changes a row of a table, so none is in a fingerprint.

- Kind: behavior
- Verify: test `mg_req_0391_folder_file_says_when_and_how`
- Phase: 0.10
- Depends: MG-REQ-0384, MG-REQ-0600
- Decision: 0201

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

- Until: 0.10 (replaced by MG-REQ-0391, decision 0201)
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
   MG-REQ-0305, until phase 0.10 (MG-REQ-0389.1);
2. MG-REQ-0366.2: `refresh`: `full`, `incremental` or `history`;
3. MG-REQ-0366.3: `key`: a name of MG-REQ-0305, or a non-empty list of them;
4. MG-REQ-0366.4: `partition_by`: `<column>:<grain>`, the column a name of MG-REQ-0305 and the
   grain one of `day`, `week`, `month`, `quarter` and `year`; from phase 0.9 also the form of
   MG-REQ-0658, and from phase 0.10 that one alone;
5. MG-REQ-0366.5: `lookback`: an integer from 0; `fresh`: a duration, a positive integer
   followed by `m`, `h` or `d`, such as `6h`; from phase 0.9 the form of MG-REQ-0384, and this
   one is deprecated until phase 0.10 removes it; `wall_time`: a duration in the form of MG-REQ-0718.1 (phase 0.8), and from phase 0.9 of
   MG-REQ-0384.1, the older one removed in phase 0.10 too;
6. MG-REQ-0366.6: `checks` (from phase 0.9 also the tables of MG-REQ-0806) and `nondeterministic`: lists of non-empty strings; `tags`: a list
   of names of MG-REQ-0305; `owner`: a non-empty string; `materialize`: a boolean; `output`:
   `"locked"`;
7. MG-REQ-0366.7: `inherit`: a boolean, in a model table only, not in `[all]`.

- Until: 0.10 (replaced by MG-REQ-0391, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0366_option_values_validated`
- Decision: 0019

### MG-REQ-0367 · Shape of an origin

The origin of MG-REQ-0335 MUST be one of: `file` and `line`, the path of the `mergus.toml`
relative to the project root with `/` and the 1-based line of the key; `convention`, for a
value taken from the folder (`publish` of MG-REQ-0304, until phase 0.10); or `default`, for the default of
section 1. A list option has one origin per item.

- Kind: behavior
- Verify: test `mg_req_0367_origin_shape`
- Depends: MG-REQ-0335
- Decision: 0019

### MG-REQ-0386 · A model says what it holds

The `description` of a declaration (MG-REQ-0600) MUST be shown wherever the model is, and it SHOULD be one sentence of 1 to 200 characters in plain
words, in the language of the project's people:

1. MG-REQ-0386.1: a longer one is accepted, as Pauta does, and shown cut with the rest one click away. That of a column is shown with the column.
2. MG-REQ-0386.2: it is shown wherever the model is (MG-REQ-1449.1), and is in the results of the commands
   that describe a model. It never changes a fingerprint, a definition hash or what runs.
3. MG-REQ-0386.3: without it the UI writes a sentence from the columns by a template (MG-REQ-1425), and
   validation says nothing.

- Kind: behavior
- Verify: test `mg_req_0386_description_shown_and_never_recomputes`
- Depends: MG-REQ-0711
- Phase: 0.11
- Decision: 0171, 0201
