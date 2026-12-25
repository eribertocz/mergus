---
id: ui-programs
title: Another program let in on one computer
crate: mergus-http
phase: "0.11"
status: draft
depends_on: [ui-api, ui-integration]
---

# Another program let in on one computer

A person may let a program of the same computer, such as Nucifraga, read Mergus and start runs
(REQ-1.8 of #906). Mergus needs none of them: with no program connected nothing changes, and one that
is stopped, slow or gone changes no screen and no run.

```
person ──allows, once, in the UI──▶ credential ──▶ program ──finds, checks, asks──▶ /api/v1
```

What this door does not protect from: a program that already runs with the person's own account
can start `mergus` itself. The door stops a program that is mistaken or deceived, not that one.

| Permission | Lets a program | On at first |
|---|---|---|
| `status` | Read runs, incidents, freshness, the graph, contracts and the code of models | yes |
| `rows` | Read rows of tables, personal values masked | no |
| `trial` | Run a draft or a branch without publishing | no |
| `operate` | Start, stop and retry `run` and `backfill` | no |

### MG-REQ-1469 · The person lets a program in

"Connect a program" in the settings of `mergus ui` MUST create a credential for one program and one
project:

1. MG-REQ-1469.1: the person types its name and chooses its permissions among the four of the table,
   each explained in one line. None includes another. The credential is 256 random bits, shown
   once to be copied, with the address of MG-REQ-1470;
2. MG-REQ-1469.2: Mergus keeps, in a file private to the user (MG-REQ-1063) outside the project, only
   what it needs to check it, its name, permissions, who allowed it, when, and its last use. It
   outlives a restart. It is in no log, event or backup of the project;
3. MG-REQ-1469.3: the settings list the programs with their last use. "Remove" ends the credential at
   once: its next request and its open streams get 401;
4. MG-REQ-1469.4: allowing, changing and removing a program are audited actions (MG-REQ-1055). Only a
   browser session of MG-REQ-1431 does them, never a program;
5. MG-REQ-1469.5: every action of a program has the `actor` {`kind`: `service`, `id`:
   `program:<name>`, `on_behalf_of`: the account of MG-REQ-1108.1}, taken from the credential, never
   from the request (MG-REQ-0264).

- Kind: behavior
- Verify: test `mg_req_1469_program_let_in_by_the_person`
- Depends: MG-REQ-1431, MG-REQ-1063, MG-REQ-0264
- Decision: 0168, 0173

### MG-REQ-1470 · A program finds Mergus and knows it is Mergus

While it serves a project, `mergus ui` MUST announce where it is:

1. MG-REQ-1470.1: it writes the document `mergus_local_door` 1 for its project in the user
   configuration folder of Mergus, private to the user: `contract`, `contract_version`, `module`
   (`mergus`), `project` (its name and a stable identifier), `address`, `api` (`v1`),
   `mergus_version`, `process` and `started_at`. It holds no secret. It is written whole on start and
   removed on stop; one left by a crash is replaced by the next start;
2. MG-REQ-1470.2: before it sends its credential, a program sends `POST /api/v1/program/hello` with a
   credential identifier and 32 random bytes. Mergus answers the HMAC-SHA-256 of those bytes, its
   address and the project, under a key derived from that credential. Another process on the same
   port cannot answer, so a program that does not get the right answer sends nothing else;
3. MG-REQ-1470.3: an unknown identifier gets an answer of the same shape and time. The path takes no
   more than 10 requests a second;
4. MG-REQ-1470.4: the rules of MG-REQ-1431.3 and .4 hold for a program, whose requests carry no
   `Origin`. A request that has one is a web page and never uses a credential;
5. MG-REQ-1470.5: two projects served at once have two announcements, and a credential works in its
   project alone.

- Kind: behavior
- Verify: test `mg_req_1470_program_finds_and_proves_mergus`
- Depends: MG-REQ-1469, MG-REQ-1433
- Decision: 0168, 0173

### MG-REQ-1471 · One table of who may do what

For every function of Mergus, one table in the repository MUST say its permission and whether it is
kept for the person. The HTTP API and the MCP adapter apply it and hold no list of their own:

1. MG-REQ-1471.1: kept for the person, on every door that a program uses: the commands of
   MG-REQ-1307 and every later one that confirms, changing a schedule or an environment, storing or
   reading a secret, deciding on personal data, `--force-schema`, publishing a model, and
   everything of MG-REQ-1469. A program gets 403 with the code of its own `MG-14xx` and the
   address of the screen where the person can do it, with what is needed already filled in and nothing
   done;
2. MG-REQ-1471.2: a word typed or a `--yes` that comes from a program is not a confirmation;
3. MG-REQ-1471.3: with `dry_run`, a kept function of `promote` and `rollback` is answered under
   `status`, so that a program can explain what would change;
4. MG-REQ-1471.4: `run` and `backfill` of a program take an idempotency key (MG-REQ-1313) and go on when
   the program ends;
5. MG-REQ-1471.5: the check fails when a command or a path of the API is missing from the table.

- Kind: behavior
- Verify: test `mg_req_1471_functions_kept_for_the_person`
- Depends: MG-REQ-1469, MG-REQ-1307, MG-REQ-1313
- Decision: 0173

### MG-REQ-1472 · Mergus says what it can do

`GET /api/v1/functions` MUST give the document `module.functions` of the ecosystem, generated from the
table of MG-REQ-1471: for each function its identifier, version, title, whether it reads, prepares or
changes, its permission, whether it is kept for the person, and its path. It lists what this version
really offers to this credential. A program learns from it what is possible; it never needs a list
of its own or a name of a version of Mergus. Until the ecosystem releases that format, Mergus writes
its own `mergus_functions` 1 with the same members.

- Kind: behavior
- Verify: test `mg_req_1472_functions_match_the_api`
- Depends: MG-REQ-1471
- Decision: 0173
