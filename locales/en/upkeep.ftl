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
upkeep-location-outside = `{ $key }.location` names a path outside every place
upkeep-location-not-directory = `{ $key }.location` is not a directory
upkeep-path-outside = `{ $key }.{ $path }` names a path outside `{ $key }.location`
upkeep-cloud-gold = the manifests of a `cloud` gold cannot be read by this release
upkeep-not-a-manifest = `{ $text }` is not a manifest identifier
upkeep-fetch-extension = Run any command that reads the gold once on this machine, which fetches the extension into the cache, then verify the copy again.
upkeep-version-unreadable = the manifest `{ $manifest }` pins a version of the table `{ $table }` that the copy cannot read: { $reason }
upkeep-not-a-snapshot = `{ $snapshot }` is not a DuckLake snapshot
upkeep-no-gold = the project has no gold
upkeep-no-cache = there is no cache directory to load the DuckDB extension `ducklake` from
upkeep-no-catalog = its catalog is not in the copy
upkeep-no-attach-string = the gold catalog has no attach string
upkeep-extension-not-cached = the DuckDB extension `{ $name }` is not in the cache
upkeep-not-copied = `{ $path }` cannot be copied: { $error }
upkeep-chain-unreadable = the manifests of the environment `{ $environment }` cannot be used: { $reason }
upkeep-at = `{ $path }`: { $error }
