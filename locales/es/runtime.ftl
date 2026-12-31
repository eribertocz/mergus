# The texts of `mergus-runtime` (MG-REQ-1318).

runtime-invalid-name = el nombre `{ $name }` ({ $kind }) no es un identificador en minúsculas; usa `{ $suggestion }`
runtime-name-taken = el nombre de modelo `{ $name }` ya lo usa `{ $path }`
runtime-file-exists = `{ $path }` ya existe
runtime-unwritable = no se puede escribir `{ $path }`: { $message }
runtime-project-not-found = no hay un `code/project.toml` en `{ $start }` ni en ninguna carpeta superior
runtime-no-ops-database = ninguna base de datos abre las operaciones del proyecto
runtime-not-a-project = `{ $given }` de `--project` no es la carpeta de un proyecto: no tiene `code/project.toml`
runtime-unknown-code = el código de error `{ $given }` no existe{ terms-did-you-mean }
runtime-invalid-setting = { $origin } pone `max_parallel` en `{ $given }`, que no es un entero desde 1
runtime-invalid-user-config = `{ $path }` no es válido: { $message }
runtime-idempotency-conflict = la clave de idempotencia `{ $key }` se usó con otros argumentos
runtime-idempotency-claimed = la clave de idempotencia `{ $key }` la tiene una llamada que sigue en marcha
runtime-port-in-use = otro programa usa el puerto { $port }
runtime-no-pieces = este programa no contiene las piezas de la interfaz, así que `ui --manifest` no tiene nada que mostrar
runtime-invalid-date = `{ $option }` es `{ $given }`, que no es una fecha `YYYY-MM-DD`
runtime-inverted-backfill = el recálculo termina en `{ $to }`, antes de empezar en `{ $from }`
runtime-unreadable = no se puede leer el proyecto: { $detail }
runtime-internal = error interno: { $detail }
runtime-not-created = no se pudo crear el entorno de Python de los pasos de Polars en la carpeta de caché `{ $cache }`: { $error }
runtime-no-cache = no se pudo crear el entorno de Python de los pasos de Polars: no hay una carpeta de caché del usuario; pon `[cache] location` en `code/project.toml`
runtime-not-installed = el entorno de Python en `{ $detail }` todavía no está creado; ejecuta `mergus python install`
runtime-mismatch = `[python] interpreter` `{ $interpreter }` tiene polars { $found }, y Mergus { $version } necesita polars { $recorded }; instala en él polars { $recorded }, o quita `[python] interpreter` para usar el entorno que administra Mergus
runtime-unusable = `[python] interpreter` `{ $interpreter }` no puede ejecutar los pasos de Polars ({ $detail }); pon uno con polars { $recorded }, o quita `[python] interpreter` para usar el entorno que administra Mergus
runtime-in-use = otro programa usa el puerto
runtime-unexpected = error[{ $code }]: { $error }
runtime-stopped = { $code }: { $message }
runtime-ended = el comando terminó con el código de salida { $code }
runtime-use = Usa `{ $name }`.
runtime-of = `{ $name }`: { $error }
runtime-no-gold-database = ninguna base de datos conecta el gold
runtime-not-a-time = `{ $given }` no es una hora de `{ $option }`
runtime-no-pointer-then = su puntero no nombraba entonces ningún manifiesto
runtime-no-table-then = el manifiesto `{ $manifest }` que nombraba entonces no tiene una tabla `{ $table }`
runtime-environment-at = el entorno `{ $environment }` a las `{ $given }`: { $why }
runtime-hint-later = Da una hora posterior a la primera publicación de `{ $environment }`, y una tabla del manifiesto que tenía entonces.
runtime-manifests = los manifiestos del entorno: { $reason }
runtime-confirm =
    { $lines }
    Escribe { $environment } para continuar:{" "}
runtime-not-confirmed = la respuesta no es `{ $environment }`: `{ $command }` no cambió nada
runtime-cannot-ask = `{ $command }` no se puede deshacer y aquí no puede pedir confirmación: la entrada estándar y el error estándar no son ambos terminales, o se dio `--json`; no se cambió nada
runtime-current-manifest = Manifiesto actual: { $id } (publicado { $published_at })
runtime-no-current-manifest = Manifiesto actual: ninguno
runtime-unknown-actor = no se sabe quién inició la ejecución: { $error }
runtime-not-run-here = `{ $command }` no se ejecuta aquí
runtime-no-errors = { $count ->
        [one] 1 modelo
       *[other] { $count } modelos
    }: sin errores
runtime-hint-keychain = Desbloquea el Llavero de macOS y ejecuta el comando de nuevo.
runtime-hint-credential-manager = Comprueba que el servicio Administrador de credenciales de Windows esté en marcha y ejecuta el comando de nuevo.
runtime-hint-secret-service = Inicia un Secret Service, como GNOME Keyring o KWallet, y ejecuta el comando de nuevo.
runtime-hint-index = Añade el índice `{ $index }` al origen.
runtime-no-entry = { $code } no tiene una entrada en el catálogo de errores
runtime-next-run-downloads = la próxima ejecución lo descarga
runtime-the-environment = el entorno `{ $name }`
runtime-environment-section = `[environments.{ $name }]` de `{ $file }`
runtime-file = `{ $file }`
runtime-the-flag = la opción `{ $flag }`
runtime-the-variable = la variable `{ $name }`
runtime-the-default = el valor predeterminado
runtime-hint-released = Usa un programa publicado, o compílalo después de `just ui`.
runtime-not-the-same-model = la forma canónica de `{ $path }` no es el mismo modelo; no se escribió nada
runtime-schema-forced = la barrera de esquema se forzó con `{ $option }`; { $findings ->
    [one] { $findings } hallazgo no bloqueó
   *[other] { $findings } hallazgos no bloquearon
  }; motivo: { $reason }
runtime-no-python = ningún Python puede leer los modelos `.py` ({ $error }): no se conocen las entradas de esos modelos, y no se juzga la frescura de las tablas cuyo linaje pasa por uno
runtime-choice = { $question } [{ $default }]:{" "}
runtime-project-name = Nombre del proyecto
runtime-catalog-kind = Catálogo: `sqlite`, en este proyecto, o el nombre del secreto con una conexión a PostgreSQL
runtime-data-place = Lugar de los archivos de datos
runtime-encrypt-data = Cifrar los archivos de datos (`true` o `false`); el catálogo guarda sus claves y Mergus no añade ninguna
runtime-who-reads-the-store = Quien puede abrir el almacén puede leerlo todo, también raw. Al catálogo lo protege el disco de este equipo, o los usuarios de PostgreSQL.
runtime-never-published = el entorno `{ $environment }` nunca publicó: no tiene un manifiesto actual
runtime-schema-unreadable = el `catalog_schema` del manifiesto actual: { $reason }
runtime-unknown = { $kind ->
        [column] la columna
       *[model] el modelo
    } `{ $given }` no existe{ terms-did-you-mean }
runtime-no-metrics = Este proyecto no tiene métricas: publica solo sus tablas, sin Menura; para añadir métricas, pon un modelo Ossie en `ossie/`.
runtime-model-lost = el manifiesto actual { $manifest } de `{ $environment }` se publicó con un modelo semántico, y el proyecto no tiene ninguno: `code/ossie/latest` no existe, y sus métricas dejarían de comprobarse; no se ejecutó nada
runtime-cannot-open-ops = ninguna base de datos puede abrir las operaciones
runtime-audit-not-appended = no se añadió nada al registro de auditoría `{ $path }`: { $error }
runtime-journal-kept = el diario `{ $path }` se conservó: { $error }
runtime-journals-kept = los diarios de `{ $path }` se conservaron: { $error }
runtime-held = `en uso por otro comando` ya existe o cambió desde que se leyó
runtime-no-journal = la carpeta `{ $path }` no puede guardar el diario de esta ejecución, que sigue sin él: { $error }
runtime-alerts-not-recorded = no se registraron los avisos de esta ejecución: { $error }
runtime-breaches-not-recorded = no se registraron los incumplimientos de frescura de esta ejecución: { $error }
runtime-no-exit-code = el código de salida { $code } no está en la tabla
runtime-instant = Al instante: prod no se movió
runtime-re-plan = Nuevo plan: { $runs } modelos se ejecutan antes de la publicación
runtime-environment = Entorno: { $name }
runtime-source = Desde: { $environment } { $manifest }
runtime-tables = Tablas: { $count }
runtime-prod-moved = promote: `prod` se movió de { $planned } a { $current } desde que se planificó el manifiesto { $manifest } de `{ $environment }`; `{ $environment }` se ejecuta de nuevo, con todas las barreras, y luego se promueve su nuevo manifiesto
runtime-new-environment = el nuevo entorno no funciona: { $error }
runtime-new-versions = el nuevo entorno tiene Python { $python } con polars { $polars }, no los registrados { $recorded_python } y { $recorded_polars }
runtime-cancelled-waiting = se canceló mientras otro comando usaba el entorno
runtime-elsewhere = el manifiesto `{ $manifest }` de `{ $environment }` nombra sus tablas en `{ $place }`, donde estaba el almacén antes de moverlo; no se cambió nada
runtime-back-to = Volver a: { $manifest } (publicado { $published_at })
runtime-run-cancelled = se canceló la ejecución; no se publicó nada
runtime-no-run = ninguna ejecución de este proyecto tiene el `run_id` `{ $run_id }`
runtime-unknown-status = el estado de ejecución `{ $status }` no se conoce
runtime-invalid-report = el informe de la ejecución no es válido: { $error }
runtime-not-scheduled = `{ $environment }` no se programa: `mergus schedule` solo ejecuta `prod` y `staging`
runtime-brake-not-resolved = no se resolvió el incidente `emergency_brake`: { $message }
runtime-no-duckdb = no hay un DuckDB disponible: no existe una carpeta de caché del usuario para sus extensiones
runtime-source-not-attached = no se puede conectar el origen `{ $source }`
runtime-not-a-secret-name = `{ $name }` es válido pero no es el nombre de un secreto
runtime-secret-value = Valor del secreto { $name }:{" "}
runtime-not-utf8 = no es UTF-8
runtime-not-a-table = no es una tabla
runtime-problems = { $problems }
runtime-unknown-key = clave desconocida `{ $key }`; la única clave es `{ $only }`
runtime-ui-how = Quien abra esta dirección puede ver y hacer todo aquí, como tú. Pulsa Intro para obtener una dirección nueva, o Ctrl-C para detenerla.
runtime-no-interface = este programa no tiene interfaz
runtime-cannot-listen = el servidor no puede escuchar: { $error }
runtime-pieces-not-json = el manifiesto de las piezas no es JSON: { $error }
runtime-pieces-no-backend = el manifiesto de las piezas no nombra un `backend`
runtime-did-not-start = la ejecución no se inició
runtime-long-without-key = la tabla `{ $table }` del origen `{ $source }` no tiene `key` y su última carga duró { $minutes } minutos o más: cuando una carga suya se interrumpe, la siguiente empieza de nuevo
runtime-fresh-without-raw = el modelo `{ $model }` tiene `fresh` y no lee ninguna tabla raw, así que el objetivo no tiene efecto: nunca le toca y nunca lo incumple
runtime-guarantee = garantía de { $table }: { $guarantee } (nivel { $level })
runtime-guarantee-because = { $guarantee }: { $reason }
runtime-coded = { $code } { $message }
runtime-write-the-catalog = `code/project.toml` escribe el almacén de una forma que este comando no cambia: escríbelo en la tabla `[warehouse]`, con una clave en cada línea, y vuelve a intentarlo
runtime-move-waits = Mientras tanto las tablas se pueden leer, y las ejecuciones esperan
runtime-the-catalog-moved = el catálogo del proyecto se movió mientras empezaba este comando: no se escribió nada, vuelve a ejecutarlo
runtime-size-unknown = no se puede saber su tamaño
runtime-bytes = { $bytes } bytes, guardado de antes de mover el catálogo
runtime-only-the-disk = solo lo protege el disco
runtime-disk-not-encrypted = El disco de esta carpeta no está cifrado, o Mergus no puede saberlo. Solo el disco protege el catálogo, `files/` y los datos sin cifrar.
runtime-publication-ended = se terminó la publicación de un comando que se detuvo antes de su fin: `{ $environment }` apunta al manifiesto { $manifest }
