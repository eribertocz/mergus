# The texts of `mergus-upkeep`: why the upkeep of a project stops (MG-REQ-1318).

upkeep-older = `{ $path }` holds state of { $found }, older than { $binary } of this binary; run `mergus migrate` first
upkeep-newer = `{ $path }` holds state of { $found }, newer than { $binary } of this binary; use a newer binary
upkeep-unreadable = the project cannot be read: { $detail }
upkeep-unwritable = `{ $path }` cannot be written: { $message }
upkeep-state-version = state version { $version }
upkeep-ops-version = mergus_ops { $version }

upkeep-never-published = the environment `{ $environment }` never published: it has no current manifest
upkeep-no-previous = the environment `{ $environment }` has no previous manifest to roll back to: every manifest before `{ $current }` was withdrawn, or there is none
upkeep-expired = the previous manifest `{ $manifest_id }` was readable until { $readable_until }: its data may have expired, so the pointer cannot move back to it
upkeep-moved = the pointer of `{ $environment }` moved during the rollback: it no longer names `{ $expected }`

upkeep-manifest-chain = the manifest `{ $manifest }` of the environment `{ $environment }` breaks its hash chain: { $reason }
upkeep-audit-chain = line { $line } of the audit log `{ $file }` breaks its hash chain: { $reason }
upkeep-place-missing = the place `{ $place }` is missing from the copy: { $reason }
upkeep-no-path = `{ $path }` does not exist
upkeep-location-outside = `{ $key }.location` names a path outside every place
upkeep-location-not-directory = `{ $key }.location` is not a directory
upkeep-path-outside = `{ $key }.{ $path }` names a path outside `{ $key }.location`
upkeep-cloud-gold = the manifests of a `cloud` gold cannot be read by this release
upkeep-not-a-manifest = `{ $text }` is not a manifest identifier
upkeep-index-malformed = the backup index is malformed
upkeep-fetch-extension = Run any command that reads the gold once on this machine, which fetches the extension into the cache, then verify the copy again.
upkeep-version-unreadable = the manifest `{ $manifest }` pins a version of the table `{ $table }` that the copy cannot read: { $reason }
upkeep-not-a-snapshot = `{ $snapshot }` is not a DuckLake snapshot
upkeep-no-gold = the project has no gold
upkeep-no-cache = there is no cache directory to load the DuckDB extension `ducklake` from
upkeep-no-catalog = its catalog is not in the copy
upkeep-no-attach-string = the gold catalog has no attach string
upkeep-extension-not-cached = the DuckDB extension `{ $name }` is not in the cache
upkeep-not-copied = `{ $path }` cannot be copied: { $error }
upkeep-write-or-migrate = Write `{ $form }`, or run `{ $command }`.
upkeep-run-migrate = Run `{ $command }`, which writes them.
upkeep-left = `{ $command }` leaves this list as it is; change it by hand.
upkeep-old-secret = `{ $path }` line { $line }: key `{ $key }` holds a secret reference in the deprecated string form; write `{ $form }`
upkeep-old-partition = `{ $path }` line { $line }: key `{ $key }` holds the deprecated form `<column>:<grain>`; write `{ $form }`
upkeep-old-value = `{ $path }` line { $line }: key `{ $key }` holds a value in a deprecated form; write `{ $form }`
upkeep-old-checks = `{ $path }` line { $line }: key `{ $model }.checks` is a list of texts, a deprecated form; { $form }
upkeep-list-unread = it could not be read
upkeep-warnings-taken = `{ $model }.warnings` is a table already: move the `warn` entries of the list to it
upkeep-entries-apart = a table cannot hold these entries together: `{ $entries }`
upkeep-entry-not-valid = an entry of it is not valid; write `[<model>.checks]` with keys such as `not_null = ["<column>"]`
upkeep-table-with = `[{ $model }.{ $name }]` with `{ $keys }`
upkeep-write-nothing = write `[{ $model }.checks]`, or nothing, since the list is empty
upkeep-write-table = write { $table }
upkeep-write-tables = write { $first } and { $second }
upkeep-chain-unreadable = the manifests of the environment `{ $environment }` cannot be used: { $reason }
upkeep-at = `{ $path }`: { $error }
