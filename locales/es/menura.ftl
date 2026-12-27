# The texts of `mergus-menura` (MG-REQ-1318).

menura-missing-member = the summary check `{ $check_id }` of `{ $target }` has no `{ $member }`; Mergus never infers it
menura-positions = the positions of its parameters are not 1 to { $count }, each once
menura-period = the parameter at position { $position } is bound to a period, which only a summary has
menura-not-scalar = the value of the parameter at position { $position } is not a scalar
menura-missing = Menura cannot be run from `{ $program }`, which is not a program there; Mergus needs Menura { $menura_version } or a later release of the same major version
menura-version = `{ $program }` is Menura { $found }, and Mergus needs Menura { $menura_version } or a later release of the same major version
menura-not-found = the project has metrics, and Mergus needs Menura { $menura_version } to check them: { $cause }; connect this machine once, or put the file `{ $menura_program }` of the release at { $menura_repository }/releases/tag/v{ $menura_version } in place and set `MERGUS_MENURA` to its path; nothing was written
menura-differs = `{ $file }` is not the archive of the release of Menura { $menura_version }: its SHA-256 is { $found }, not { $expected }; it was deleted, and nothing in it was run
menura-not-kept = Menura { $menura_version } cannot be kept in `{ $folder }`: { $reason }
menura-compile = `{ $menura_program } { $command }` failed: { $message }
menura-command = `{ $menura_program } { $command }` failed: { $message }
menura-grain = the grain `{ $grain }` does not group exactly into `{ $coverage }`
menura-range-period = the period `{ $period }` is not a real `{ $grain }` period
