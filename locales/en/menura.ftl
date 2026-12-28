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

menura-field-missing = a check of its document lacks a field of the vendored schema
menura-not-json = its output is not JSON: { $error }
menura-no-document = it printed no valid `{ $contract }` document
menura-schema-not-json = the vendored schema is not JSON: { $error }
menura-schema-not-valid = the vendored schema does not compile: { $error }
menura-not-of-schema = its document does not match the vendored schema at `{ $at }`: { $error }
menura-exited = it exited with status { $code }
menura-signalled = a signal ended it
menura-the-variable = the environment variable `MERGUS_MENURA`
menura-the-download = the copy Mergus downloaded
menura-not-used = { $error }; it is not used
menura-program-of = { $program }` of `{ $variable }
menura-no-archive = its release has no archive for { $os } on { $arch }
menura-no-cache = there is no user cache directory to download it to
menura-none-forbidden = none is on this machine, and `{ $no_download }=1` forbids its download
menura-none-yet = none is on this machine yet
menura-none-and = none is on this machine, and { $error }
menura-after-notices = { $notices }; { $cause }
