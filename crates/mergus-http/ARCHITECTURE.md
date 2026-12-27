# mergus-http architecture

## Main types

| Type | Role |
|---|---|
| `Server` | The `Interface` of `mergus-runtime`: the files it serves, and `listen` |
| `gate::pass` | What every request passes, and what every answer gets on its way out |
| `sessions::Sessions` | The token that opens the next session, and the sessions open |
| `events::Events` | The last events, kept once for every page |
| `pages::Pages` | The files of the UI, and the pieces that their manifest names |
| `body` | The bodies a request may have, which the fuzz target `http_json` reads |
| `File` | A file of the UI: its path and its bytes |

## Data flow

A request, on the one thread of the server:

1. `gate::pass` checks the `Host`, the `Origin` and, under `/api`, `Sec-Fetch-Site`, the cookie of
   the session and what a request that changes something carries, in that order. A request refused
   gets a status and nothing else.
2. The router gives it to `pages`, or to `api`. An action goes through a channel to the command,
   whose answer comes back to the request that waits for it.
3. The answer gets the headers that every answer has, and what is known of the request without
   its values goes to the log of the command.

An event told by the command is written once, as every stream will send it, in a queue of 10,000.
A stream has only its place in that queue, and moves when its page takes what it was given: a slow
page holds nothing, and finds its stream closed when it is more than 1,000 events behind.

`Listening::stop` ends the streams and accepts nothing more; the thread ends when the requests that
write are answered, or when their time is over.

The files of the UI:

1. `just ui` writes `ui/dist/`.
2. `build.rs` joins those files, sorted by path, in one block, each after a line with its path and
   a line with its length, and writes a table of where each one starts and ends.
3. The crate embeds the block and the table. `files` and `file` give parts of the block, which is
   never copied.
4. `cargo xtask ui-embedded --binary <file>` writes the block again from `ui/dist/` and looks for
   it in a release binary: a binary with no files, or with others, does not hold it.

## Dependencies

- `mergus-runtime`: the traits and the types that the server and the command `ui` share.
- `mergus-contracts`: the trace of a request.
- `axum`, `tokio`, `futures-util`: HTTP/1, its thread and its streams.
- `serde`, `serde_json`: the bodies, and the manifest of the pieces.
- `subtle`: the comparison of secrets.
