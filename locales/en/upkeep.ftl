# The texts of `mergus-upkeep`: why the upkeep of a project stops (MG-REQ-1318).

upkeep-older = `{ $path }` holds state of the state version { $found }, older than the state version { $binary } of this binary: this version does not read it; move `{ $path }` away to begin again. No table of the store is touched
upkeep-newer = `{ $path }` holds state of the state version { $found }, newer than the state version { $binary } of this binary; use a newer binary, or move `{ $path }` away to begin again. No table of the store is touched
upkeep-unreadable = the project cannot be read: { $detail }
upkeep-unwritable = `{ $path }` cannot be written: { $message }

upkeep-never-published = the environment `{ $environment }` never published: it has no current manifest
upkeep-no-previous = the environment `{ $environment }` has no previous manifest to roll back to: every manifest before `{ $current }` was withdrawn, or there is none
upkeep-expired = the previous manifest `{ $manifest_id }` was readable until { $readable_until }: its data may have expired, so the pointer cannot move back to it
upkeep-moved = the pointer of `{ $environment }` moved during the rollback: it no longer names `{ $expected }`

upkeep-manifest-chain = the manifest `{ $manifest }` of the environment `{ $environment }` breaks its hash chain: { $reason }
upkeep-audit-chain = line { $line } of the audit log `{ $file }` breaks its hash chain: { $reason }
upkeep-place-missing = the place `{ $place }` is missing from the copy: { $reason }
upkeep-no-path = `{ $path }` does not exist
upkeep-place-outside = `{ $key }` names a path outside every place
upkeep-not-directory = `{ $key }` is not a directory
upkeep-catalog-in-postgres = `{ $key }` is in PostgreSQL, whose own backup keeps it
upkeep-object-store = the manifests of a store whose data is in an object store cannot be read by this release
upkeep-not-a-manifest = `{ $text }` is not a manifest identifier
upkeep-fetch-extension = Run any command that reads the gold once on this machine, which fetches the extension into the cache, then verify the copy again.
upkeep-version-unreadable = the manifest `{ $manifest }` pins a version of the table `{ $table }` that the copy cannot read: { $reason }
upkeep-not-a-snapshot = `{ $snapshot }` is not a DuckLake snapshot
upkeep-no-cache = there is no cache directory to load the DuckDB extension `ducklake` from
upkeep-no-catalog = its catalog is not in the copy
upkeep-extension-not-cached = the DuckDB extension `{ $name }` is not in the cache
upkeep-not-copied = `{ $path }` cannot be copied: { $error }
upkeep-chain-unreadable = the manifests of the environment `{ $environment }` cannot be used: { $reason }
upkeep-at = `{ $path }`: { $error }
upkeep-move-not-empty = `{ $place }` already holds the tables of a store, which are not a copy of this one
upkeep-move-may-not-create = the user of the connection `{ $place }` may not make a schema in its database
upkeep-move-differs = the copy is not the same: `{ $what }`; the project goes on with the catalog it had
upkeep-move-busy = another command of this project is running
upkeep-move-failed = the catalog was not moved, and the project goes on with the one it had: to { $doing }: { $error }
upkeep-move-former-stays = the project uses its new catalog, but the former one could not be renamed: { $reason }; the same command tries it again
upkeep-move-to-connect = connect
upkeep-move-to-flush = write to data files the rows that the catalog keeps
upkeep-move-to-make = make the new tables
upkeep-move-to-copy = copy `{ $table }`
upkeep-move-to-read-back = read the copy back
upkeep-move-to-rename = rename the former files
upkeep-move-to-lock = hold the other commands
upkeep-of-operations = operations: { $error }
upkeep-move-from-to = Catalog: from `{ $from }` to `{ $to }`; the data files stay where they are
upkeep-move-copies = Copied and compared: { $tables } tables, { $versions } versions and { $files } data files of the store, and { $operations } rows of the history of Mergus
