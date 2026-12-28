---
id: ui-api
title: mergus ui, its local server, the HTTP API and live events
crate: mergus-http
phase: "0.10"
status: draft
depends_on: [ui-integration, contracts-events, architecture-crates]
---

# Local server and HTTP API

`mergus ui` starts a server on the user's own machine that serves the UI files and the Mergus
HTTP API of one project. The server is an edge (MG-REQ-0114): every request becomes one request
of the command API (MG-REQ-0116). Phase 0.10 serves only the local machine; a server reached
from other machines, with OIDC, is server mode (phase 1.4).

```
browser ──HTTP, token──▶ mergus-http ──typed request──▶ command API of mergus-runtime
        ◀──JSON, Server-Sent Events── result, rows, events
```

| Path under `/api/v1` | Gives |
|---|---|
| `POST /session` | The exchange of the token for the session (MG-REQ-1431.1) |
| `GET /project` | Name, version, language, `time_zone` (an IANA name), `environments` with the `published_at` of each (`null` when it never published), capabilities of this server |
| `GET /start`, `POST /projects` | The first page, and a project created or opened from it (MG-REQ-1461) |
| `GET /graph` | The nodes and edges of the map (MG-REQ-1448) |
| `GET /lineage/{ref}` | The path of a table or a column, as `mergus_lineage` (MG-REQ-1450) |
| `GET /status`, `/incidents`, `/runs`, `/runs/{run_id}` | The documents of the commands `status`, `run status` and of the ops tables. `/incidents` takes `state` (`open` or `resolved`) and `env` |
| `GET /tables` | The tree of Stored data, by parts (MG-REQ-1466) |
| `GET /tables/{ref}`, `/tables/{ref}/rows` | One table: contract, quality, versions; its rows as typed JSON |
| `GET /tables/{ref}/download` | A published table as a file (MG-REQ-1463) |
| `GET /connections`, `/connections/{name}`, `/connections/{name}/tables`; `POST /connections/check`; `DELETE /connections/{name}`, `/connections/{name}/tables/{table}` | The sources with their secrets by origin, the tables that one offers, whether one answers, and what is removed (MG-REQ-1478, MG-REQ-1459, MG-REQ-1482) |
| `GET /models` | The list of models (MG-REQ-1479) |
| `GET /settings` | Personal columns, findings and alerts, with no value (MG-REQ-1447) |
| `GET /schedule` | The triggers with their next time, and whether the scheduler runs (MG-REQ-1444.7, MG-REQ-1462) |
| `GET /search` | Models, tables, columns, sources, runs and incidents that match `text`, by the rule of MG-REQ-1442.3, 20 at most, as `ceyx.search_entry` |
| `POST /uploads` | A file the person chose, streamed to disk (MG-REQ-1451.1); only for the mini-host |
| `GET /models/{name}`, `PUT`, `POST`, `DELETE` | The code of a model and its parts; from phase 0.12 its draft, saved whole (MG-REQ-0377.7), and its publication (MG-REQ-1467) |
| `POST /models/{name}/parts/{part}/result` | The rows of a part (MG-REQ-0625), from phase 0.12 |
| `POST /proposals` | What Mergus proposes for a file or a table: columns, types, key, the lines it would write (MG-REQ-1451) |
| `PUT /sources/{name}`, `/schedule`, `/alerts` | The declaration of a source, of when it runs, of who is told (MG-REQ-1434) |
| `POST /actions/{command}` | One command that changes something (MG-REQ-1433) |
| `GET /events` | The live event stream (MG-REQ-1432) |

### MG-REQ-1430 · mergus ui

`mergus ui [--port <n>] [--no-open] [--lang <language>] [--env <name>]` MUST serve the UI of the
project in the current directory until it is stopped:

1. MG-REQ-1430.1: it listens on `127.0.0.1` only, on the given port or on a free one that the
   system chooses, writes the address with its token (MG-REQ-1431.1) on standard output and
   opens it in the user's browser as MG-REQ-1431.7 says, unless `--no-open` is given or there is no browser. A port in
   use stops it with its own next free `MG-14xx` code and exit code 1.
2. MG-REQ-1430.2: it starts even when the project has errors, and the UI shows them where they
   are. Outside a project it does what MG-REQ-1461 says.
3. MG-REQ-1430.3: it holds no lock while idle: every command works in a terminal at the same
   time, and two servers may serve one project.
4. MG-REQ-1430.4: Ctrl+C stops accepting requests, waits up to 10 seconds for the requests that
   write, and exits 0. A run started from the UI is a process of its own that goes on: stopping
   the server never stops or damages a run. Its output goes to a private file under `.mergus/work/`, removed
   when it ends without an internal error, and never to the server.
5. MG-REQ-1430.5: `--env` picks the environment shown first, by default the one MG-REQ-1206.3
   gives. With `--json` it writes one document `mergus_ui` 1.0.0, as soon as it listens: `contract`,
   `contract_version` and `address`, all required.

- Kind: behavior
- Verify: test `mg_req_1430_ui_command_serves_the_project`
- Depends: MG-REQ-0116, MG-REQ-1206
- Decision: 0144, 0186

### MG-REQ-1431 · Only the person who started the server reaches it

The server MUST refuse every request that does not prove it comes from the browser session of
the person who started it or, from phase 0.12, from a program that person let in (MG-REQ-1469):

1. MG-REQ-1431.1: each start creates a random token of 256 bits. The first address carries it
   after `#`, so it is in no request line and no log; the page takes it out of the address and exchanges it once, within 60
   seconds, with `POST /session` and the body `{"token": "…"}`, which answers 204 with a session cookie `HttpOnly`, `SameSite=Strict`, with path `/` and no expiry
   date. The token is used once; a new address is printed when the user presses Enter in the
   terminal.
2. MG-REQ-1431.2: a request without a valid session gets 401 with no detail. The UI files
   themselves need no session and hold no data.
3. MG-REQ-1431.3: a request whose `Host` is not the address served, or that has an `Origin`
   other than it, gets 403, so that a web page open in the same browser cannot call the server
   (DNS rebinding and cross-site requests). There is no CORS header, except on the files of a
   piece (MG-REQ-1456.2).
4. MG-REQ-1431.4: a request that changes something also carries the header `X-Mergus-Request`
   and a body of type `application/json`; otherwise it gets 403.
5. MG-REQ-1431.5: the content security policy of MG-REQ-1406 is `default-src 'none'` and opens
   only what the UI uses, from its own origin, with no `unsafe-inline` and no `unsafe-eval`.
   Every response has `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer` and,
   under `/api`, `Cache-Control: no-store`.
6. MG-REQ-1431.6: the token, the cookie and the values of a request body are never logged.
7. MG-REQ-1431.7: the token is never an argument of a program, which other accounts of the computer can list. The
   browser opens a file under `.mergus/work/` that only the person can read and that leads to the address; it is
   removed when the token is used, and after 60 seconds at most. The address on standard output serves a browser
   that cannot read the file.

- Kind: behavior
- Verify: test `mg_req_1431_server_refuses_foreign_requests`
- Depends: MG-REQ-1406
- Decision: 0144, 0186

### MG-REQ-1432 · Live events

`GET /api/v1/events` MUST be a Server-Sent Events stream with what changes in the project,
whoever changed it: the UI, a terminal, the scheduler or an editor:

1. MG-REQ-1432.1: its events are those of `contracts/events.md` of every run in progress, read
   from the journals, and four of the server: `project_changed` with the paths of the files
   changed, `published` with the environment and the new manifest, `incident` with its
   identifier and state, and `resync`. A page opens one stream, which all its parts share.
2. MG-REQ-1432.2: an event reaches the page within one second of being written.
3. MG-REQ-1432.3: each event has an `id`. A page that reconnects with `Last-Event-ID` gets what
   it missed, up to the last 10,000 events; when that is not enough it gets `resync` and reads
   everything again. The parameter `after` does the same as the header, which a relay does not
   carry.
4. MG-REQ-1432.4: a page that reads slowly never slows a run or another page: past 1,000
   events waiting, its stream is closed and it reconnects.
5. MG-REQ-1432.5: the stream answers its first byte within 2 seconds and sends at least a comment
   every 15 seconds, so that a relay that closes a silent stream keeps it. A relay may still close it
   at any time, and `after` loses nothing.

- Kind: behavior
- Verify: test `mg_req_1432_live_events_from_any_origin`
- Depends: MG-REQ-0260, MG-REQ-1102
- Decision: 0144, 0186

### MG-REQ-1433 · Requests, results and errors of the API

The API MUST be the OpenAPI 3.1 document `schemas/mergus_http/v1/openapi.json`, from which the
types of the server and of the UI are generated (MG-REQ-0188):

1. MG-REQ-1433.1: where a command has a contract document (`mergus_status`, `mergus_lineage`,
   `mergus_diff`), the response is that document, unchanged. Lists are paged with `limit` (100
   by default, 1,000 at most) and an opaque `cursor`: `{"items": […], "cursor": "…"}`, with no `cursor` on
   the last page.
2. MG-REQ-1433.2: rows are JSON: the columns with name and DuckDB type, and the rows as lists of
   values, each the text DuckDB gives for it, or `null`, so that no number loses a digit. A
   request gives at most 1,000 rows, with `offset` and `limit`, and says when more follow. A value
   over 16 KB is cut, with its length, and is read whole on its own request. Values of `pii` columns are masked as MG-REQ-1404 says before they
   leave the server.
3. MG-REQ-1433.3: an error is `application/problem+json` with `type`, `title`, `status`,
   `code` (the `MG-` code), `message`, `hint` and, when known, `location`: the content of the
   `diagnostic` the CLI gives for the same request. An unexpected failure has the code of an
   internal error and no internal detail.
4. MG-REQ-1433.4: `POST /actions/{command}` takes the options of the command, an idempotency
   key (MG-REQ-1313) that the page creates once per intent, and, for a command of MG-REQ-1307,
   the word the user typed, which counts only from a browser session (MG-REQ-1471.2). With `dry_run` it returns what would change. It answers 202 with a
   `run_id` for a command that runs, whose progress is in the events, and never blocks on it.
5. MG-REQ-1433.5: every response that shows an environment names the manifest it was read from,
   and a page asks for its other parts at the same manifest, so that one screen never mixes two
   publications.
6. MG-REQ-1433.6: an answer to a piece that is not a stream fits in one message of its host
   (MG-REQ-1456.4): rows stop before it, and `/graph` and the lists give pages.

- Kind: behavior
- Verify: test `mg_req_1433_api_follows_its_openapi_document`
- Phase: 0.11
- Depends: MG-REQ-0188, MG-REQ-1313, MG-REQ-1307
- Decision: 0144, 0147, 0187

### MG-REQ-1434 · A save never loses another change

Every request that changes a project file MUST carry the hash of the file as the page read it.
The runtime compares it with the file on disk and, when they differ, writes nothing and answers
409 with its own next free `MG-14xx` code. The page then shows both texts side by side and lets
the user keep one or edit the result. Files are written whole or not at all (a temporary file
and a rename). Undo in the editor (MG-REQ-1408.5, phase 0.12) is a new save and follows this rule.

- Kind: behavior
- Verify: test `mg_req_1434_concurrent_edit_is_refused`
- Phase: 0.11
- Depends: MG-REQ-0377
- Decision: 0144

### MG-REQ-1458 · One number follows a request through the platform

1. MG-REQ-1458.1: the HTTP API accepts the header `traceparent` of W3C Trace Context. Every log
   record of that request, and the run it starts, carry its trace identifier as `trace_id`, an
   optional member of their contracts. A command also takes it from the variable `TRACEPARENT`, which is how the
   run started by the server gets it, and one started by a CI job.
2. MG-REQ-1458.2: a missing or malformed header is ignored: the request goes on, without
   `trace_id`, and answers the same.
3. MG-REQ-1458.3: the header is data from outside: it never decides a permission, a result or a
   fingerprint, and nothing but the identifier is kept from it.

- Kind: behavior
- Verify: test `mg_req_1458_a_request_is_followed_by_its_trace`
- Depends: MG-REQ-1433, MG-REQ-0260
- Decision: 0168, 0186
