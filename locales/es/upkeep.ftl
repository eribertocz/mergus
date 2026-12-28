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
upkeep-location-outside = `{ $key }.location` nombra una ruta fuera de todos los lugares
upkeep-location-not-directory = `{ $key }.location` no es una carpeta
upkeep-path-outside = `{ $key }.{ $path }` nombra una ruta fuera de `{ $key }.location`
upkeep-cloud-gold = esta versión no puede leer los manifiestos de un gold `cloud`
upkeep-not-a-manifest = `{ $text }` no es un identificador de manifiesto
upkeep-fetch-extension = Ejecuta una vez en este equipo cualquier comando que lea el gold, que descarga la extensión a la caché, y luego verifica la copia de nuevo.
upkeep-version-unreadable = el manifiesto `{ $manifest }` fija una versión de la tabla `{ $table }` que la copia no puede leer: { $reason }
upkeep-not-a-snapshot = `{ $snapshot }` no es una instantánea de DuckLake
upkeep-no-gold = el proyecto no tiene gold
upkeep-no-cache = no hay una carpeta de caché desde la que cargar la extensión de DuckDB `ducklake`
upkeep-no-catalog = su catálogo no está en la copia
upkeep-no-attach-string = el catálogo de gold no tiene un texto de conexión
upkeep-extension-not-cached = la extensión de DuckDB `{ $name }` no está en la caché
upkeep-not-copied = `{ $path }` no se puede copiar: { $error }
upkeep-chain-unreadable = no se pueden usar los manifiestos del entorno `{ $environment }`: { $reason }
upkeep-at = `{ $path }`: { $error }
