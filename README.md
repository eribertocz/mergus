# Mergus

Mergus is a single command-line binary that builds a governed data platform from a project
folder. It extracts sources into encrypted raw storage on DuckLake, transforms them with SQL
and Python models, tests them with quality gates, protects personal data at the door, and
publishes verified gold tables whose catalog is validated by Menura. Every run is planned
before it executes, journaled, and recorded in a hash-chained audit log.

## Status

Mergus is in early development and not ready for production data. The released version is
**0.7.0**. With it, you can:

- create a project, or a demo project with `mergus init --demo`, and check it with
  `mergus validate`, `mergus plan` and `mergus ls`;
- load sources into encrypted raw storage, resuming an interrupted load;
- run SQL and Python models, tests and quality gates, and publish gold with its manifest and
  catalog;
- handle personal data, read the run journal, the run report and the `ops` tables, and
  verify the audit log with `mergus audit verify`.

The [changelog](CHANGELOG.md) lists what each release added.

## Try it from a release

From version 0.8.0, every [GitHub release](https://github.com/eribertocz/mergus/releases)
carries an archive per platform, holding the `mergus` binary, `LICENSE` and `NOTICE`:

| Platform | Archive |
|---|---|
| Linux x86_64 (static, musl) | `mergus-<version>-x86_64-unknown-linux-musl.tar.gz` |
| Linux arm64 (static, musl) | `mergus-<version>-aarch64-unknown-linux-musl.tar.gz` |
| macOS arm64 | `mergus-<version>-aarch64-apple-darwin.tar.gz` |
| macOS x86_64 | `mergus-<version>-x86_64-apple-darwin.tar.gz` |
| Windows x64 | `mergus-<version>-x86_64-pc-windows-msvc.zip` |

Each release also carries `SHA256SUMS`, a Sigstore signature bundle (`.sigstore.json`) of
`SHA256SUMS` and of every archive, and a CycloneDX SBOM (`.cdx.json`) per platform.

Download your archive with `SHA256SUMS` and `SHA256SUMS.sigstore.json`, then verify them
before you run anything. With [cosign](https://docs.sigstore.dev/cosign/system_config/installation/),
check that the release workflow of this repository signed the checksums at that tag:

```sh
version=0.8.0
cosign verify-blob SHA256SUMS \
  --bundle SHA256SUMS.sigstore.json \
  --certificate-identity "https://github.com/eribertocz/mergus/.github/workflows/release.yml@refs/tags/v$version" \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

Then check the archive against the checksums (`shasum -a 256 --check --ignore-missing
SHA256SUMS` on macOS):

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

Unpack it and try the demo in an empty folder:

```sh
tar -xzf "mergus-$version-x86_64-unknown-linux-musl.tar.gz"
mkdir demo && cd demo
../mergus init --demo --yes
../mergus validate
../mergus plan
```

## License, security and contributing

- License: [LICENSE](LICENSE), with the notices in [NOTICE](NOTICE), the pledge in
  [LICENSE-PLEDGE.md](LICENSE-PLEDGE.md) and the trademark policy in
  [TRADEMARKS.md](TRADEMARKS.md).
- Security policy: [SECURITY.md](SECURITY.md).
- Contribution guide: [CONTRIBUTING.md](CONTRIBUTING.md), with the
  [governance](GOVERNANCE.md) and the [code of conduct](CODE_OF_CONDUCT.md).
