---
id: governance-docs
title: User documentation
crate: none
phase: "0.12"
status: draft
depends_on: [cli-errors]
---

# Documentation

### MG-REQ-1781 · Four kinds of page

User documentation in `docs/` MUST be organized as tutorials, how-to guides, reference and
explanations (Diátaxis), in English and in Spanish (MG-REQ-1716).

- Kind: process
- Verify: review `docs-structure`

### MG-REQ-1782 · Generated reference

The reference of commands, of every TOML key and of every contract MUST be generated from the
CLI parser and the JSON Schemas; CI fails when it is out of date.

- Kind: process
- Verify: check `docs-generated`

### MG-REQ-1716 · Two languages, always in step

Every page of `docs/en/` MUST have the page of the same path in `docs/es/`, and a change to
an English page MUST update its Spanish page in the same pull request.

1. MG-REQ-1716.1: a Spanish page starts with front matter `translated_from: <hash>`, the
   SHA-256 of the English page it was translated from. The check fails when a page has no
   pair, or when the hash is not that of the English page of the same commit.
2. MG-REQ-1716.2: the generated reference (MG-REQ-1782) is generated in both languages. The
   Spanish `description` of a schema property is a key of `locales/es/schema.ftl`: `schema-`,
   the schema's file name without extension, `-`, and the property's JSON pointer, with every
   `.`, `/` and `~1` written as `-`. Commands, keys and codes are the same in both languages.
3. MG-REQ-1716.3: code examples are the same in both languages, and both run (MG-REQ-1783).
4. MG-REQ-1716.4: the same holds for the message files and the error catalog
   (MG-REQ-1318.5): a pull request never leaves Spanish behind English.

- Kind: process
- Verify: check `docs-translated`
- Decision: 0132

### MG-REQ-1783 · Examples that run

Every code example in the documentation MUST run in CI against the simulator.

- Kind: process
- Verify: check `docs-examples`

### MG-REQ-1784 · Offline docs

`mergus docs` MUST serve the documentation of the installed version without network.

- Kind: behavior
- Verify: test `mg_req_1784_docs_offline`

### MG-REQ-1785 · Docs for AI assistants

The documentation site MUST publish `llms.txt` and clean Markdown pages.

- Kind: process
- Verify: check `docs-llms`

### MG-REQ-1786 · One vocabulary

CLI messages, UI and documentation MUST use the terms of `spec/glossary.md`, and in Spanish
their fixed words of `locales/es/terms.ftl` (MG-REQ-1318.4); a vocabulary linter in CI flags
forbidden synonyms.

- Kind: process
- Verify: check `vocabulary`

### MG-REQ-1787 · Agent guide

The documentation MUST include a page "Use Mergus from an agent", linked from `llms.txt`,
generated from `mergus schema --all` and `describe --json`. It shows the approval-by-Git flow
(MG-REQ-0191), the exit codes, `hint` and `next` (MG-REQ-1334) and the MCP adapter
(MG-REQ-0290), with one example that runs in CI.

- Kind: process
- Verify: check `docs-agent-guide`
- Depends: MG-REQ-1785, MG-REQ-0191
- Decision: 0010

### MG-REQ-1788 · Agent skills

Mergus MUST ship versioned agent skills, one task recipe per common job (add a source, add a
model, fix a failing test, investigate a failed run, promote a change), that use only the CLI
and MCP doors and the approval-by-Git flow (MG-REQ-0191). Each skill MUST have an example that
runs in CI.

- Kind: process
- Verify: check `docs-agent-skills`
- Depends: MG-REQ-1787
- Decision: 0011
