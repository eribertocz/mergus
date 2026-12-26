# Mergus

Mergus is a single command-line binary that builds a governed data platform from a project
folder. It extracts sources into encrypted raw storage on DuckLake, transforms them with SQL
and Python models, tests them with quality gates, protects personal data at the door, and
publishes verified gold tables whose catalog is validated by Menura. Every run is planned
before it executes, journaled, and recorded in a hash-chained audit log.

## Status

Mergus is in early development and not ready for production data. The released version is
**0.9.1**. With it, you can:

- create a project, or a demo project with `mergus init --demo`, and check it with
  `mergus validate`, `mergus plan` and `mergus ls`;
- load sources into encrypted raw storage, resuming an interrupted load;
- write models step by step, in DuckDB SQL or as Polars functions in Python, with typed
  parameters, look at any step over all its rows with `mergus preview`, and check each save with
  `mergus dev`;
- run the models with tests and quality gates, and publish gold with its manifest and catalog;
- handle personal data, read the run journal, the run report and the `ops` tables, and
  verify the audit log with `mergus audit verify`;
- run unattended with `mergus schedule`, triggers, freshness, retries and time limits, and see
  why a model ran or waited with `mergus why`;
- compare, promote and roll back environments with `mergus diff`, `promote` and `rollback`;
- follow a project with `mergus status`, `lineage`, `audit --at`, `run status` and alerts;
- move the state of a project to a new version with `mergus migrate`, which makes a backup first,
  and check a backup with `mergus backup verify`.

The [changelog](CHANGELOG.md) lists what each release added.

## Try it from a release

From version 0.9.1, every [GitHub release](https://github.com/eribertocz/mergus/releases)
carries an archive per platform, holding at its root the `mergus` binary, `LICENSE` and
`NOTICES`, with the license of every third-party crate linked into the binary:

| Platform | Archive |
|---|---|
| Linux x86_64 (static, musl) | `mergus-<version>-linux-x86-64.tar.gz` |
| Linux arm64 (static, musl) | `mergus-<version>-linux-arm64.tar.gz` |
| macOS arm64 | `mergus-<version>-macos-arm64.tar.gz` |
| macOS x86_64 | `mergus-<version>-macos-x86-64.tar.gz` |
| Windows x64 | `mergus-<version>-windows-x86-64.zip` |

Each archive has a CycloneDX SBOM, `mergus-<version>-<platform>.cdx.json`. The release also
carries `mergus-<version>-release.json`, the release sheet of the Ornis delivery
contract, which describes the release to an installer; `mergus-<version>-sha256sums.txt`, the
checksums of every other file; and, for each of these files, `<file>.sigstore.json`: a Sigstore bundle of its SLSA provenance, signed
by the release workflow and recorded in the public transparency log.

Download your archive with `mergus-<version>-sha256sums.txt` and its `.sigstore.json`, then
verify them before you run anything. With
[cosign](https://docs.sigstore.dev/cosign/system_config/installation/) 3 or later, check
that the release workflow of this repository attested the checksums at that tag:

```sh
version=0.9.1
cosign verify-blob-attestation "mergus-$version-sha256sums.txt" \
  --bundle "mergus-$version-sha256sums.txt.sigstore.json" \
  --type slsaprovenance1 \
  --certificate-identity "https://github.com/eribertocz/mergus/.github/workflows/release.yml@refs/tags/v$version" \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

Then check the archive against the checksums (`shasum -a 256 --check --ignore-missing
"mergus-$version-sha256sums.txt"` on macOS):

```sh
sha256sum --check --ignore-missing "mergus-$version-sha256sums.txt"
```

Unpack it and try the demo in an empty folder:

```sh
tar -xzf "mergus-$version-linux-x86-64.tar.gz"
mkdir demo && cd demo
../mergus init --demo --yes
../mergus validate
../mergus plan
```

`../mergus run` then publishes the demo. A project with metrics, a semantic model in `ossie/` as
the demo has, needs [Menura](https://github.com/eribertocz/menura) to check them: Mergus uses the
`menura` on `PATH` or `MERGUS_MENURA` names, or downloads its release once and verifies it.
A project without metrics needs neither.

Until version 0.12, whoever can read the catalog of the encrypted raw storage can read its data:
the catalog holds the keys, so keep it where only you can read it.

## License, security and contributing

- License: [LICENSE](LICENSE), with the notices in [NOTICE](NOTICE), the pledge in
  [LICENSE-PLEDGE.md](LICENSE-PLEDGE.md) and the trademark policy in
  [TRADEMARKS.md](TRADEMARKS.md).
- Security policy: [SECURITY.md](SECURITY.md).
- Contribution guide: [CONTRIBUTING.md](CONTRIBUTING.md), with the
  [governance](GOVERNANCE.md) and the [code of conduct](CODE_OF_CONDUCT.md).
