# Mergus

Mergus is a single command-line binary that builds a governed data platform from a project
folder. It loads sources as they are into a DuckLake store that belongs to the company, transforms
them there with SQL and Python models, tests them with quality gates, protects personal data at the door, and
publishes verified gold tables whose catalog is validated by Menura. Every run is planned
before it executes, journaled, and recorded in a hash-chained audit log.

## Status

Mergus is in early development and not ready for production data. The released version is
**0.9.1**. With it, you can:

- create a project, or a demo project with `mergus init --demo`, and check it with
  `mergus validate`, `mergus plan` and `mergus ls`;
- load sources into raw tables, resuming an interrupted load;
- write models in DuckDB SQL or as Polars functions in Python, look at any of them over all its
  rows with `mergus preview`, and check each save with `mergus dev`;
- run the models with tests and quality gates, and publish gold with its manifest and catalog;
- handle personal data, read the run journal, the run report and the `ops` tables, and
  verify the audit log with `mergus audit verify`;
- run unattended with `mergus schedule`, triggers, freshness, retries and time limits, and see
  why a model ran or waited with `mergus why`;
- compare, promote and roll back environments with `mergus diff`, `promote` and `rollback`;
- follow a project with `mergus status`, `lineage`, `audit --at`, `run status` and alerts;
- check a backup of a project with `mergus backup verify`.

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

## Where a project keeps its data

From version 0.10, a project is one folder with four parts. Only `code/` goes to Git:

| Part | Holds | Another place |
|---|---|---|
| `code/` | `project.toml`, models with their declarations, sources, seeds | |
| `warehouse/` | the store: the tables of raw, intermediate and gold | `[warehouse] location` and `data` |
| `files/` | files that are no tables; there when you use it | `[files] location` |
| `mergus/` | what was published, and the history of the runs | |

What a run works with is in the cache folder of your user, never in the project: deleting it while
Mergus is stopped loses nothing.

**The store belongs to the company.** It is open Parquet files and a DuckLake catalog. Any program
that opens DuckLake reads it while Mergus runs, when it is off and after it was removed: `mergus
catalog open` writes the lines for DuckDB and for Python. Removing Mergus deletes no table.

**The catalog is one SQLite file**, or a PostgreSQL database when several computers work on the
store. `mergus catalog move --to postgres --catalog-secret <name>` takes a project from one to the
other, and `--to sqlite` back, without moving a data file.

**Who can open the store can read all of it, raw too.** With `[warehouse] encrypted = true` each data
file has a key of its own, and the catalog holds the keys: Mergus adds none. So the catalog is
protected by the disk of the computer, or by the users of PostgreSQL. `files/` and the history of the
runs are never encrypted by Mergus: only the disk protects them. `mergus doctor` says which of these
disks is not encrypted, or that it cannot tell.

**A folder of the network** may hold the data and `files/`: `mergus validate` and `mergus doctor` warn
that a load is slower there and stops when the network does. It never holds a catalog in SQLite, which
can lose data there: that project is refused. The tests recognize NFS 4 and SSHFS as folders of the
network, and ext4 as a disk of the computer; Mergus also knows the names of NFS 3, SMB, WebDAV, AFP,
9P, AFS, Ceph, GlusterFS, Lustre, S3FS, GCS FUSE and rclone.

## How a model is written

From version 0.10, a model is written in Pauta 1, a format of its own that no tool owns. Its
documents and its cases are in [vendor/pauta/](vendor/pauta/), and `mergus --version --json` says
the version and the commit that this Mergus follows. A model is two files, a declaration and its
code:

```yaml
# code/models/gold/sales/orders_by_day.model.yaml
pauta: 1
name: gold.sales.orders_by_day
code: {duckdb: orders_by_day.sql}
inputs:
  orders: raw.orders
key: [day]
columns:
  day: date
  amount: {type: "decimal(18,2)", required: true}
```

```sql
-- code/models/gold/sales/orders_by_day.sql
SELECT order_date AS day, CAST(sum(amount) AS DECIMAL(18, 2)) AS amount
FROM orders
GROUP BY order_date
```

- The declaration gives the table its name, whatever the file and its folder are called. A name may
  have capitals, accents and any alphabet. What is in the schema `gold`, or in one that begins with
  `gold.`, is published; `intermediate` is kept in the store and is not published.
- The code reads each input by the name on the left, and nothing else: no other table, no file and
  no address. It runs as it is written, on the version of DuckDB that Mergus has.
- `columns` says the types of the result. If the code gives another, the run stops and says the
  `CAST` to write.
- A table loaded from a source is `raw.<table>`, and its own declaration has `external: true`.
- `stored: false` keeps no table: the step is computed each time that it is read, which is how a
  model of `intermediate` is drafted. A model of gold is always stored.
- `checks` say what the rows must be, and `examples` what the code gives for rows that are written in
  the declaration. A run that breaks one publishes nothing.
- When and how a model runs (`every`, `fresh`, `wall_time`, `memory` and others) is in the
  `mergus.toml` of its folder. None of it changes the result, so changing it computes nothing again.

Tables go through three layers, which other tools call by other names:

| Mergus | dbt | Databricks | What it holds |
|---|---|---|---|
| `raw` | sources | bronze | what the sources gave, as they gave it |
| `intermediate` | staging, intermediate | silver | the steps that clean and join |
| `gold` | marts | gold | what is published |

An intermediate model that reads gold works, and `mergus validate` warns of it.

`mergus new model <name>` writes both files. With the code alone, `mergus declare <table or file>`
drafts the declaration: the tables that it reads and the types of its columns, as DuckDB gives them.
The first load of a table that a model reads writes its declaration too. What is not known is said,
never guessed, and a declaration that exists changes only when you confirm its lines. `mergus test`
tries the examples of the models without reading any data.

A run stops before it publishes a change that breaks who reads a table, such as a column that is
removed, and says who reads it: `mergus run --accept <table>` goes on, and it is written who did. `mergus mv <table> <new name>` renames a table: its
declaration, those that read it and, for a loaded table, the table in the store with its history,
all or nothing; `--dry-run` shows what would change.

A project of 0.9 does not run as it is: `mergus validate` says, for each former form, the file, the
line and what to write in its place.

## License, security and contributing

- License: [LICENSE](LICENSE), with the notices in [NOTICE](NOTICE), the pledge in
  [LICENSE-PLEDGE.md](LICENSE-PLEDGE.md) and the trademark policy in
  [TRADEMARKS.md](TRADEMARKS.md).
- Security policy: [SECURITY.md](SECURITY.md).
- Contribution guide: [CONTRIBUTING.md](CONTRIBUTING.md), with the
  [governance](GOVERNANCE.md) and the [code of conduct](CODE_OF_CONDUCT.md).
