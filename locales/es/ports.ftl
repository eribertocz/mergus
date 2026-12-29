# The texts of `mergus-ports`: why the outside world did not answer (MG-REQ-1318).

## The errors

ports-not-found = no se encontró `{ $target }`: { ports-cannot-it }
ports-unreachable = no se puede llegar a `{ $target }`: { ports-cannot-it }{ ports-explained }
ports-storage-full = el disco o la cuota están llenos: { ports-cannot }{ ports-explained }
ports-access-denied = se denegó el acceso a `{ $target }`: { ports-cannot-it }{ ports-explained }
ports-undecodable = no se puede descodificar `{ $target }`: { ports-cannot-it }{ ports-explained }
ports-failed = { ports-cannot }: { $detail }
ports-timed-out = `{ $target }` tardó demasiado: { ports-cannot-it }
ports-stopped = `{ $target }` no terminó en { $after } y se detuvo: { ports-cannot-it }
ports-conflict = `{ $target }` ya existe o cambió desde que se leyó
ports-refused = { $detail }
ports-unsupported-type = `{ $name }` no es un tipo de columna de DuckDB que Mergus pueda crear
ports-store-not-connected = PostgreSQL no abrió el almacén con la conexión de su secreto{ $place ->
    [none] { "" }
   *[other] {" "}(`{ $place }`)
  }
ports-extension-unavailable = la extensión de DuckDB `{ $extension }` no está en `{ $directory }` y no se puede descargar de `{ $host }`
ports-extension-rejected = la extensión de DuckDB `{ $extension }` en `{ $directory }` no pasó la comprobación de firma de DuckDB: { $detail }; elimina su archivo de la caché para que se descargue de nuevo
ports-unverified-tls = la conexión de PostgreSQL `{ $connection }` pone `sslmode={ $sslmode }`, que no verifica el certificado del servidor ni su nombre; solo puede hacerlo una conexión local, así que usa `sslmode=verify-full`
ports-unencrypted-catalog = los datos del almacén `{ $catalog }` no están cifrados, y el proyecto dice que sí
ports-contended = otros programas escribían en el mismo sitio cada vez que Mergus lo intentó, y no se escribió nada: { $detail }
ports-encrypted-catalog = los datos del almacén `{ $catalog }` están cifrados, y el proyecto dice que no
ports-moved-without-data = el almacén se movió sin todos sus datos: `{ $file }` no está en la carpeta `{ $folder }`, y no se cambió nada; copia de nuevo la carpeta completa del almacén
ports-other-data-path = el catálogo del almacén recuerda sus datos en `{ $remembered }`, y el proyecto da `{ $given }`; pon en `data` de `[warehouse]` la carpeta que contiene los datos
ports-session-parameter-set = el valor de conexión del origen `{ $source_name }` ya define `{ $parameter }`, que Mergus define en cada sesión con un origen
ports-python-not-found = no se encontró ningún intérprete de Python; se probó { $searched }
ports-python-syntax = { $detail }
ports-cancelled = se canceló la operación
ports-lock-refused = la sesión bloqueada rechazó la instrucción: { $access }
ports-asked-file = pidió leer o escribir un archivo
ports-asked-url = pidió llegar a una URL
ports-asked-attach = pidió conectar una base de datos
ports-asked-install = pidió instalar una extensión
ports-asked-load = pidió cargar una extensión
ports-asked-setting = pidió cambiar un ajuste
ports-could-not-reach = no se pudo llegar a `{ $host }`: { $detail }
ports-could-not-write = no se pudo escribir `{ $path }`: { $detail }
ports-unconfined-missing = un modelo de Polars solo se ejecuta en un proceso confinado: este equipo no puede confinar un proceso: { $mechanism ->
    [none] un mecanismo para este sistema operativo
   *[other] { $mechanism }
  } no está disponible ({ $detail })
ports-unconfined-unreadable = un modelo de Polars solo se ejecuta en un proceso confinado: un proceso confinado no puede leer `{ $path }`; para permitirlo, ejecuta: { $command }

## What failed: a port and what it was doing

ports-port = { $port ->
    [file-system] el sistema de archivos
    [network] la red
    [object-store] el almacén de objetos
    [source] el conector de orígenes
    [database] la base de datos
    [sql-parser] el analizador de SQL
   *[process] el sistema operativo
    [python] el ejecutor de Python
    [environment] el entorno del proceso
    [keychain] el llavero
    [random] el generador de números aleatorios
  }
ports-cannot = { ports-port } no puede { $operation ->
    [answer-from] responder desde
    [append] añadir a
    [attach] conectar
    [connect-to] conectarse a
    [copy] copiar
    [create] crear
    [delete] borrar
    [describe] describir
    [draw] obtener
    [enter] entrar en
    [find] encontrar
    [flush] vaciar
    [get] obtener
    [interrupt] interrumpir
    [list] listar
    [lock] bloquear
    [open] abrir
    [parse] analizar
    [put] poner
    [read] leer
    [receive-from] recibir de
    [remove] eliminar
    [rename] cambiar el nombre de
    [resolve] resolver
   *[run] ejecutar
    [send-request-to] enviar una solicitud a
    [send-to] enviar a
    [start] iniciar
    [stop] detener
    [wait-for] esperar a
    [write] escribir
  } `{ $target }`
ports-cannot-it = { ports-port } no puede { $operation ->
    [answer-from] responder desde ahí
    [append] añadirle nada
    [attach] conectarlo
    [connect-to] conectarse
    [copy] copiarlo
    [create] crearlo
    [delete] borrarlo
    [describe] describirlo
    [draw] obtenerlo
    [enter] entrar
    [find] encontrarlo
    [flush] vaciarlo
    [get] obtenerlo
    [interrupt] interrumpirlo
    [list] listarlo
    [lock] bloquearlo
    [open] abrirlo
    [parse] analizarlo
    [put] ponerlo
    [read] leerlo
    [receive-from] recibir nada de ahí
    [remove] eliminarlo
    [rename] cambiarle el nombre
    [resolve] resolverlo
   *[run] ejecutarlo
    [send-request-to] enviarle una solicitud
    [send-to] enviarle nada
    [start] iniciarlo
    [stop] detenerlo
    [wait-for] esperarlo
    [write] escribirlo
  }
ports-explained = { $explained ->
    [yes] : { $detail }
   *[no] { "" }
  }

## What it was working on

ports-a-child-process = un proceso hijo
ports-this-executable = el ejecutable de este proceso
ports-current-directory = la carpeta actual
ports-a-secret = un secreto
ports-process-sid = el SID del token del proceso
ports-python-tree = el árbol de un archivo de Python

## Why it failed

ports-why-shorter = es más corto que la parte que hay que conservar
ports-why-no-file-name = no tiene nombre de archivo
ports-why-no-directory = no es una carpeta
ports-why-no-duckdb = no es una base de datos de DuckDB
ports-why-keychain-unreached = no se puede llegar al llavero
ports-why-no-text = el valor no es un texto válido
ports-why-keychain-refused = el llavero rechazó la operación
ports-why-invalid-request = la solicitud no es válida
ports-why-unsaid = el sistema no lo dice
ports-why-no-pipes = no tiene tuberías
ports-why-unreadable-output = no se puede leer su salida
ports-why-none = este puerto no tiene ninguno
ports-why-not-detached = estos procesos no pueden durar más que este
ports-why-archive-lacks = el archivo comprimido no contiene `{ $program }`
ports-change-list = `to_json({ $column }) AS { $column }` para conservarla entera, como texto, o `unnest({ $column }) AS { $column }` para una fila por elemento
ports-change-nested = `to_json({ $column }) AS { $column }` para conservarla entera, como texto
ports-change-other = `CAST({ $column } AS VARCHAR) AS { $column }` para conservarla como texto
ports-no-limit = no se puede limitar una conexión a `{ $shown }`
ports-no-macro-files = esta base de datos no puede ejecutar archivos de macros
ports-no-second-connection = esta conexión no puede abrir otra a su base de datos
ports-no-describe-query = esta conexión no puede describir `{ $sql }`
ports-duckdb-path-not-unicode = el archivo DuckDB `{ $path }` no es Unicode válido
ports-why-answered = respondió { $status }
ports-why-redirects = demasiadas redirecciones
ports-no-create-stream = este sistema de archivos no puede crear `{ $path }` como flujo
ports-no-create-conditionally = este sistema de archivos no puede crear `{ $path }` con una condición
ports-no-remove-directory = este sistema de archivos no puede eliminar la carpeta `{ $path }`
ports-no-rename = este sistema de archivos no puede cambiar el nombre de `{ $from }` a `{ $to }`
ports-no-rename-directory = este sistema de archivos no puede cambiar el nombre de la carpeta `{ $from }` a `{ $to }`
ports-no-describe = este sistema de archivos no puede describir `{ $path }`
ports-metadata-not-text = los metadatos del catálogo DuckLake no son texto
ports-no-write-conditionally = este almacén de objetos no puede escribir `{ $key }` con una condición
ports-not-confined = estos procesos no se pueden confinar
ports-why-no-tree = no es un árbol de Python: { $error }
ports-why-tree-version = la versión { $found } del árbol de Python no es { $expected }
ports-why-it-failed = falló: { $error }
ports-why-no-paths = no dice dónde están sus archivos: { $error }
ports-duckdb-cannot-run = la base de datos no puede ejecutar una instrucción: DuckDB falló: { $error }
ports-location-not-unicode = la ubicación `{ $path }` no es Unicode válido
ports-why-duckdb-failed = DuckDB falló: { $error }
ports-temporary-not-unicode = la carpeta temporal `{ $path }` no es Unicode válido
ports-extensions-not-unicode = la carpeta de extensiones `{ $path }` no es Unicode válido
ports-memory-limit = DuckDB dio `{ $memory }` como su `memory_limit`
ports-keychain-entry = la entrada del llavero del servicio `{ $service }` y la cuenta `{ $account }`
ports-why-no-http-method = `{ $method }` no es un método HTTP
ports-the-server = el servidor
ports-why-printed = mostró { $error }
ports-python-not-recorded = no hay un entorno de Python registrado para { $system } en { $processor }
ports-why-stopped = se detuvo
ports-why-no-versions = no informa de sus versiones: { $error }
ports-wrong-sha = `{ $archive }` de `{ $host }` tiene el SHA-256 { $found }, no el registrado { $recorded }
ports-uv-cannot-run = `uv` no se puede ejecutar: { $error }
ports-uv-failed = `uv` falló: { $detail }
ports-why-process-id = identificador de proceso { $pid }
ports-parser-not-open = el analizador de SQL no puede leer una instrucción: no está abierto
ports-parser-cannot-read = el analizador de SQL no puede leer una instrucción: { $error }
ports-no-select-list = este analizador no puede analizar una lista de selección

ports-why-archive-unreadable = el archivo comprimido no se puede leer
ports-said = { $said }
ports-of-archive = `{ $archive }`: { $error }
