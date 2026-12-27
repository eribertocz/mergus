# Fuzz targets

One target per input Mergus reads from outside (MG-REQ-0158). `tests/levels.toml` maps each
input to its target, and the check `cargo xtask fuzz-targets` fails when one is missing.

| Target | Input |
|---|---|
| `project_toml` | `project.toml`, `sources/*.toml`, `mergus.toml` and `ids.toml` |
| `user_toml` | the user configuration file |
| `selectors` | the words of a selection and the value of `--exclude` |
| `polars_arrow` | the Arrow files and the report of the Python child |
| `http_json` | the bodies of the requests to `mergus ui` |
| `menura_documents` | what the commands of Menura print |

Run one from the root of the repository, with `cargo-fuzz` and a nightly compiler:

```sh
export ASAN_OPTIONS=allocator_may_return_null=1
cargo +nightly fuzz run project_toml -- -max_total_time=600 -malloc_limit_mb=0
```

The two settings let `polars_arrow` refuse a file that declares a huge block, as the allocator
of the system does, instead of counting it as a crash.

A `cargo-fuzz` installed as a ready binary on Linux builds for musl, where the sanitizer does
not work: add `--target x86_64-unknown-linux-gnu` after `run`, as the nightly workflow does.

The nightly workflow runs each target 10 minutes. When an input crashes, add it to
`corpus/<target>/` with a name that says what it is, and fix the crash: the test
`mg_req_0158_corpora_replay` of `mergus-cli` replays every corpus on each pull request, so it
fails before the fix and passes after it.
