# mergus-http

The Mergus HTTP API and UI files; maps requests onto the command API (phase 0.10).

## What it does

- Is the server of `mergus ui`: `Server` listens on 127.0.0.1 only, and gives the files of the UI,
  those of its pieces and the API to the browser of the person who started it (MG-REQ-1430).
- Lets nobody else in (MG-REQ-1431). A token of 256 bits, in the address after `#`, opens one
  session once; a request without a session, for another host, from another origin or without the
  header `X-Mergus-Request` is refused. Whoever has the session can see and do everything, as the
  person who started the server: there are no users and no roles here, and restricting who sees
  or does what needs a host such as Ceyx (MG-REQ-1410).
- Gives the live events of the project at `/api/v1/events` as Server-Sent Events, and to a page
  that comes back what it missed, up to the last 10,000 (MG-REQ-1432).
- Passes `POST /api/v1/actions/run` to the command, which starts the run (MG-REQ-1409).
- Gives the files of a piece with the headers of the contract of its host, so that they have no
  network and no access to the page around them (MG-REQ-1456).
- Holds the files of `ui/dist/` inside the program, so that the UI works with no internet and no
  other program installed (MG-REQ-1436). Without `ui/dist/`, it holds one page that says how to
  build it. Rust alone builds the crate: `just ui` is the only step that needs Node.

## What it does not

- It knows nothing of a project, reads no file and starts no process: the command `ui` of
  `mergus-runtime` tells it what happens and does what a page asks.
- It draws no secret and measures no minute: the command offers a token and withdraws it.
- It writes no log: it keeps what each request was answered, with no value of it, for the command.
- It builds no file of the UI and changes none: their names, sizes and hashes are checked by
  `cargo xtask ui-embedded`.
