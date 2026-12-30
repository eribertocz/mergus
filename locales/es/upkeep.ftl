# The texts of `mergus-upkeep`: why the upkeep of a project stops (MG-REQ-1318).

upkeep-older = `{ $path }` tiene el estado de la versión de estado { $found }, más antigua que la versión de estado { $binary } de este binario: esta versión no lo lee; aparta `{ $path }` para empezar de nuevo. No se toca ninguna tabla del almacén
upkeep-newer = `{ $path }` tiene el estado de la versión de estado { $found }, más nueva que la versión de estado { $binary } de este binario; usa un binario más nuevo, o aparta `{ $path }` para empezar de nuevo. No se toca ninguna tabla del almacén
upkeep-unreadable = no se puede leer el proyecto: { $detail }
upkeep-unwritable = no se puede escribir `{ $path }`: { $message }

upkeep-never-published = el entorno `{ $environment }` nunca publicó: no tiene un manifiesto actual
upkeep-no-previous = el entorno `{ $environment }` no tiene un manifiesto anterior al que volver: todos los anteriores a `{ $current }` fueron retirados, o no hay ninguno
upkeep-expired = el manifiesto anterior `{ $manifest_id }` se podía leer hasta { $readable_until }: sus datos pueden haber caducado, así que el puntero no puede volver a él
upkeep-moved = el puntero de `{ $environment }` se movió durante la vuelta atrás: ya no nombra `{ $expected }`

upkeep-manifest-chain = el manifiesto `{ $manifest }` del entorno `{ $environment }` rompe su cadena de hashes: { $reason }
upkeep-audit-chain = la línea { $line } del registro de auditoría `{ $file }` rompe su cadena de hashes: { $reason }
upkeep-place-missing = el lugar `{ $place }` falta en la copia: { $reason }
upkeep-no-path = `{ $path }` no existe
upkeep-place-outside = `{ $key }` nombra una ruta fuera de todos los lugares
upkeep-not-directory = `{ $key }` no es una carpeta
upkeep-catalog-in-postgres = `{ $key }` está en PostgreSQL, cuya propia copia de seguridad lo guarda
upkeep-object-store = esta versión no puede leer los manifiestos de un almacén cuyos datos están en un almacén de objetos
upkeep-not-a-manifest = `{ $text }` no es un identificador de manifiesto
upkeep-fetch-extension = Ejecuta una vez en este equipo cualquier comando que lea el gold, que descarga la extensión a la caché, y luego verifica la copia de nuevo.
upkeep-version-unreadable = el manifiesto `{ $manifest }` fija una versión de la tabla `{ $table }` que la copia no puede leer: { $reason }
upkeep-not-a-snapshot = `{ $snapshot }` no es una instantánea de DuckLake
upkeep-no-cache = no hay una carpeta de caché desde la que cargar la extensión de DuckDB `ducklake`
upkeep-no-catalog = su catálogo no está en la copia
upkeep-extension-not-cached = la extensión de DuckDB `{ $name }` no está en la caché
upkeep-not-copied = `{ $path }` no se puede copiar: { $error }
upkeep-chain-unreadable = no se pueden usar los manifiestos del entorno `{ $environment }`: { $reason }
upkeep-at = `{ $path }`: { $error }
upkeep-move-not-empty = `{ $place }` ya contiene las tablas de un almacén, que no son una copia de este
upkeep-move-may-not-create = el usuario de la conexión `{ $place }` no puede crear un esquema en su base de datos
upkeep-move-differs = la copia no es igual: `{ $what }`; el proyecto sigue con el catálogo que tenía
upkeep-move-busy = otro comando de este proyecto está en marcha
upkeep-move-failed = el catálogo no se movió, y el proyecto sigue con el que tenía: al { $doing }: { $error }
upkeep-move-former-stays = el proyecto usa su catálogo nuevo, pero el anterior no se pudo renombrar: { $reason }; el mismo comando lo intenta de nuevo
upkeep-move-to-connect = conectar
upkeep-move-to-flush = escribir en archivos de datos las filas que guarda el catálogo
upkeep-move-to-make = crear las tablas nuevas
upkeep-move-to-copy = copiar `{ $table }`
upkeep-move-to-read-back = volver a leer la copia
upkeep-move-to-rename = renombrar los archivos anteriores
upkeep-move-to-lock = detener los demás comandos
upkeep-of-operations = operaciones: { $error }
upkeep-move-from-to = Catálogo: de `{ $from }` a `{ $to }`; los archivos de datos se quedan donde están
upkeep-move-copies = Se copian y se comparan: { $tables } tablas, { $versions } versiones y { $files } archivos de datos del almacén, y { $operations } filas del historial de Mergus
