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
| UI labels, help, quick actions, confirmations | a person | English and Spanish |
| Terminal text: errors (title, cause, fix), prompts, summaries, `--help` | a person | English and Spanish |
| Documentation | a person | English and Spanish (MG-REQ-1716) |
| Error codes `MG-####`, commands, options, TOML keys, column names | both | the same in every language |
| `--json` output and events | a program | English, or the language the caller asks with `--lang` |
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
(`.ftl`), never from a string in the code.

1. MG-REQ-1318.1: the files are `locales/<language>/<area>.ftl`, with `<language>` `en` or
   `es`. English is the source: every message exists in `en`, and `es` holds the same keys
   with the same variables.
2. MG-REQ-1318.2: a message receives its values as named variables (`{ $count }`,
   `{ $model }`); code never joins translated pieces into a sentence. Numbers, dates and
   plurals are formatted by Fluent for the language.
3. MG-REQ-1318.3: the error catalog (MG-REQ-1331) has one file per code and language:
   `errors/MG-####.md` in English and `errors/es/MG-####.md` in Spanish, with the same
   sections. The code, the exit code and the rule IDs are the same in both.
4. MG-REQ-1318.4: the fixed Spanish word of each glossary term (`spec/glossary.md`) is a
   Fluent term in `locales/es/terms.ftl` (`-run = ejecución`), and Spanish messages use the
   term, never another word (MG-REQ-1786). Spanish text is neutral and addresses the reader
   as "tú".
5. MG-REQ-1318.5: the check `messages` fails when a key of `en` is missing in `es` or the
   reverse, when their variables differ, when a `.ftl` file does not parse, or when a
   user-facing string literal is passed to an output function.

- Kind: process
- Verify: check `messages`
- Decision: 0132

### MG-REQ-1319 · Choosing the language

1. MG-REQ-1319.1: in the terminal the language is the first of: the option `--lang`, the
   variable `MERGUS_LANG`, then the POSIX variables `LC_ALL`, `LC_MESSAGES` and `LANG`, and on
   Windows the user's display language. A value that starts with `es` gives Spanish; any
   other value, or none, gives English. An invalid `--lang` or `MERGUS_LANG` is an invalid
   command line (MG-REQ-0297).
2. MG-REQ-1319.2: in the UI the language is the one the host gives (`ui/integration.md`).
   Standalone (`mergus ui`), it is a control in Settings that starts from the browser's
   language and is kept in the browser.
3. MG-REQ-1319.3: the language is a person's choice: no project file holds it, and two people
   of one project may use different languages.
4. MG-REQ-1319.4: a message missing in the chosen language is shown in English.

- Kind: behavior
- Verify: test `mg_req_1319_language_chosen_by_option_variable_and_system`
- Decision: 0132

### MG-REQ-1320 · The language changes text only

The language MUST change only text shown to a person. With any language, every result, file,
contract document, event, journal, `ops` row, alert, exit code and fingerprint MUST be the
same, byte for byte (MG-REQ-0149).

1. MG-REQ-1320.1: with `--json`, every `message`, `hint` and `cause` is in English unless the
   caller gives `--lang`; then they are in that language, and every other member is the same.
   A variable or the system's language never changes `--json` output. What is stored
   (journals, reports, `ops` rows) and what is sent (alerts) is always in English.
3. MG-REQ-1320.3: Mergus writes its own messages in the language asked: a host shows them as
   they come and translates nothing of Mergus.
2. MG-REQ-1320.2: a value the user wrote is never translated, changed or re-cased.

- Kind: behavior
- Verify: test `mg_req_1320_language_changes_only_human_text`
- Decision: 0132
