# The texts of `mergus-upkeep`: why the upkeep of a project stops (MG-REQ-1318).

upkeep-older = `{ $path }` holds state of { $found }, older than { $binary } of this binary; run `mergus migrate` first
upkeep-newer = `{ $path }` holds state of { $found }, newer than { $binary } of this binary; use a newer binary
upkeep-unreadable = the project cannot be read: { $detail }
upkeep-unwritable = `{ $path }` cannot be written: { $message }
upkeep-state-version = state version { $version }
upkeep-ops-version = mergus_ops { $version }
