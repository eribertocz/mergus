---
id: cli-languages
title: English and Spanish text for people
crate: mergus-cli
phase: "0.10"
status: draft
depends_on: [cli-output, cli-errors, governance-docs]
---

# Languages

Mergus speaks English and Spanish to people, and English to programs unless they ask for
Spanish. The repository
stays in English (MG-REQ-0001); a second language lives only in translation files.

| Text | Read by | Language |
|---|---|---|
| UI labels, help, actions, confirmations | a person | English and Spanish |
| Terminal text: errors (title, cause, fix), prompts, summaries, `--help` | a person | English and Spanish |
| Documentation | a person | English and Spanish (MG-REQ-1716) |
| Error codes `MG-####`, commands, options, TOML keys, column names | both | the same in every language |
| `message` and `hint` of `--json` events | a program | English, or the language the caller asks with `--lang` |
| Contracts, journals, reports, `ops` tables, alerts | a program | English |
| Names and descriptions the user wrote (models, columns, owners) | a person | shown as written |

```ftl
# locales/en/cli.ftl
run-published = Published { $count ->
    [one] { $count } table
   *[other] { $count } tables
  } to { $environment }.

# locales/es/cli.ftl
run-published = { $count ->
    [one] Se publicó { $count } tabla
   *[other] Se publicaron { $count } tablas
  } en { $environment }.
```

### MG-REQ-1318 · Text for people comes from message files

Every text Mergus shows to a person MUST come from a message file in Project Fluent syntax
(`.ftl`) or from the error catalog, never from a string in the code.

1. MG-REQ-1318.1: the files are `locales/<language>/<crate>.ftl`, with `<language>` `en` or
   `es` and `<crate>` the crate's name without `mergus-`, plus `terms.ftl`, `schema.ftl`
   and, for the UI, `ui/<part>.ftl`: one file for its components, one for its frame and one
   per section. English is the source: every key exists in `en`, and `es`
   holds the same keys with the same variables. `en/schema.ftl` is generated from the
   `description` of the schemas (MG-REQ-0385) and is never edited by hand. The key of a schema
   property is `schema-`, the schema's file name without extension, `-`, and the property's
   JSON pointer, with every `.`, `/` and `~1` written as `-`.
2. MG-REQ-1318.2: output functions take a message key and named variables (`{ $count }`,
   `{ $model }`), never text; code never joins translated pieces into a sentence. Numbers,
   dates and plurals are formatted by Fluent for the language.
3. MG-REQ-1318.3: the error catalog (MG-REQ-1331) has one file per code and language:
   `crates/mergus-cli/errors/MG-####.md` in English and `crates/mergus-cli/errors/es/MG-####.md`
   in Spanish. A Spanish file keeps the English headings (`## Cause`, `## Example`, `## Fix`)
   and list lines (`- Exit code:` …) of MG-REQ-1335 and translates only the text under them;
   MG-REQ-1346.3 takes `why` from the file of the language.
4. MG-REQ-1318.4: `locales/es/terms.ftl` fixes one Spanish word per term of `spec/glossary.md`
   (`-run = ejecución`) and lists the Spanish synonyms the `vocabulary` check forbids
   (MG-REQ-1786). Spanish messages use the terms. Spanish text is neutral and addresses the
   reader as "tú".
5. MG-REQ-1318.5: the check `messages` fails when a key used in code is missing in `en`, a
   key of `en` other than `schema.ftl`'s is unused, a key is in one language and not the
   other, the variables of a key differ between languages, a `.ftl` file does not parse, or a
   Spanish catalog file is missing or its headings and list lines differ from the English one.
6. MG-REQ-1318.6: the translation files are `locales/es/`, `crates/mergus-cli/errors/es/` and
   the documentation pages of `docs/es/` (MG-REQ-1716). They are the only place of the
   repository with text in a language other than English (MG-REQ-0001), and the `language`
   check skips them.

- Kind: process
- Verify: check `messages`
- Decision: 0132, 0146

### MG-REQ-1319 · Choosing the language

The language of a command or of the UI MUST be the one its user asks for, English by
default.

1. MG-REQ-1319.1: in the terminal the language is the first of: the option `--lang`, the
   variable `MERGUS_LANG`, then the first of the POSIX variables `LC_ALL`, `LC_MESSAGES` and
   `LANG` that is set and not empty, and on Windows the user's display language. `--lang` and
   `MERGUS_LANG` accept exactly `en` or `es`; any other value is an invalid command line
   (MG-REQ-0297), except that an invalid `MERGUS_LANG` is ignored with a warning on standard
   error when `--json` is given, so a variable never breaks `--json`. A system value gives
   Spanish when it is `es` or starts with `es_`, `es-`,
   `es.` or `es@`; any other system value, or none, gives English.
2. MG-REQ-1319.2: in the UI the language is the one the host passes to the pieces it shows,
   `en` or `es`. Standalone (`mergus ui`), it is a control of the frame (MG-REQ-1439.4) that starts from the
   browser's language and is kept in the browser.
3. MG-REQ-1319.3: the language is a person's choice: no project file holds it, and two people
   of one project may use different languages.
4. MG-REQ-1319.4: a message missing in the chosen language is shown in English.

- Kind: behavior
- Verify: test `mg_req_1319_language_chosen_by_option_variable_and_system`
- Decision: 0132

### MG-REQ-1320 · The language changes text only

The language MUST change only text shown to a person. With any language, every result, file,
contract document, journal, report, `ops` row, alert, exit code and fingerprint MUST be the
same, byte for byte (MG-REQ-0149), and so MUST every member of `--json` output other than
`message` and `hint`.

1. MG-REQ-1320.1: Mergus writes its own messages in the language asked: a host passes the
   user's language and shows them as they come; it translates nothing of Mergus.
2. MG-REQ-1320.2: with `--json`, `message` and `hint` are in English unless the caller gives
   `--lang`; then they are in that language. A variable or the system's language never
   changes `--json` output; `mergus schedule` passes its `--lang` to the runs it starts
   (MG-REQ-0748.4). What is stored (journals, reports, `ops` rows) and what is sent
   (alerts) is always in English.
3. MG-REQ-1320.3: a value the user wrote is never translated, changed or re-cased.

- Kind: behavior
- Verify: test `mg_req_1320_language_changes_only_human_text`
- Decision: 0132
