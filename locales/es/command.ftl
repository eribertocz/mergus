# The texts of `mergus-command`: why a command line is refused (MG-REQ-1318).

command-unknown-command = comando desconocido `{ $given }`; ¿quisiste decir `{ $closest }`?
command-unknown-option = opción desconocida `{ $given }`; ¿quisiste decir `{ $closest }`?
command-unexpected-argument = argumento inesperado `{ $given }`: `{ $command }` no admite más argumentos
command-conflicting-options = `{ $first }` y `{ $second }` no se pueden usar juntas
command-missing-command = no se dio ningún comando; ¿quisiste decir `{ $closest }`?
command-missing-value = la opción `{ $option }` necesita un valor
command-repeated-option = la opción `{ $option }` se dio más de una vez
command-invalid-value = `{ $given }` no es un valor de `{ $argument }`
command-invalid-limit = `{ $given }` no es un valor de `{ $option }`
command-secret-argument = `secret set` solo admite el nombre del secreto; el valor se lee de la entrada estándar
command-invalid-reason = el motivo de `--reason` debe tener un texto de como máximo { $limit } caracteres
command-missing-argument = `{ $command }` necesita el argumento `{ $argument }`

command-hint-use = Usa `{ $closest }`.
command-hint-write-value = Escribe el valor después de `{ $option }`.
command-hint-give-once = Da `{ $option }` una sola vez.
command-hint-reason = Da a `--reason` un texto de 1 a { $limit } caracteres que no sean solo espacios.
command-hint-remove = Quita `{ $given }`.
command-hint-remove-one = Quita `{ $first }` o `{ $second }`.
command-hint-secret = Da solo el nombre y escribe el valor en la entrada estándar.
command-hint-schema = Nombra un comando o da `--all`.
command-hint-lineage = Da `--upstream` o `--downstream`.
command-hint-give = Da `{ $argument }`.
command-hint-from-zero = Da un entero desde 0, como `3`.
command-hint-duration = Da un entero positivo y `s`, `m` o `h`, como `30m`.
command-hint-time = Da una hora RFC 3339 con desfase, como `2026-11-22T10:00:00Z`.
command-hint-port = Da un puerto del 1 al 65535, como `4173`.
command-hint-base = Da una dirección `https`, como `https://mergus.example.com`.
command-hint-positive = Da un entero positivo, como `1000`.
