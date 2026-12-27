# The texts of `mergus-command`: why a command line is refused (MG-REQ-1318).

command-unknown-command = unknown command `{ $given }`; did you mean `{ $closest }`?
command-unknown-option = unknown option `{ $given }`; did you mean `{ $closest }`?
command-unexpected-argument = unexpected argument `{ $given }`: `{ $command }` takes no more arguments
command-conflicting-options = `{ $first }` and `{ $second }` cannot be used together
command-missing-command = no command given; did you mean `{ $closest }`?
command-missing-value = option `{ $option }` needs a value
command-repeated-option = option `{ $option }` is given more than once
command-invalid-value = `{ $given }` is not a value of `{ $argument }`
command-invalid-limit = `{ $given }` is not a value of `{ $option }`
command-secret-argument = `secret set` takes only the name of the secret; the value is read from standard input
command-invalid-reason = the reason of `--reason` must hold text of at most { $limit } characters
command-missing-argument = `{ $command }` needs the argument `{ $argument }`

command-hint-use = Use `{ $closest }`.
command-hint-write-value = Write the value after `{ $option }`.
command-hint-give-once = Give `{ $option }` once.
command-hint-reason = Give `--reason` a text of 1 to { $limit } characters that is not only white space.
command-hint-remove = Remove `{ $given }`.
command-hint-remove-one = Remove `{ $first }` or `{ $second }`.
command-hint-secret = Give only the name, and write the value on standard input.
command-hint-schema = Name a command, or give `--all`.
command-hint-lineage = Give `--upstream` or `--downstream`.
command-hint-give = Give `{ $argument }`.
command-hint-from-zero = Give an integer from 0, such as `3`.
command-hint-duration = Give a positive integer and `s`, `m` or `h`, such as `30m`.
command-hint-time = Give an RFC 3339 time with an offset, such as `2026-11-22T10:00:00Z`.
command-hint-port = Give a port from 1 to 65535, such as `4173`.
command-hint-base = Give an `https` address, such as `https://mergus.example.com`.
command-hint-positive = Give a positive integer, such as `1000`.
