# The texts of `mergus-cycle` (MG-REQ-1318).

cycle-never-published = el entorno `{ $environment }` nunca publicó: no tiene un manifiesto actual
cycle-unreadable = el entorno `{ $environment }` no se puede comparar: { $reason }
cycle-shared-store = `{ $path }` línea { $line }: raw y gold están detrás de la misma { $key } `{ $value }`; raw y gold tienen que ser almacenes separados, cada uno con sus propias credenciales
cycle-not-prod-store = `{ $environment }` no se puede promover a `prod`: la promoción necesita un entorno que escriba en el almacén de `prod`, como `staging`
cycle-promote-never-published = el entorno `{ $environment }` nunca publicó: no tiene un manifiesto actual
cycle-not-on-branch = el commit `{ $commit }` no es alcanzable desde la rama `{ $branch }`: solo un commit de `{ $branch }` se promueve a `prod`
cycle-prod-moved = `prod` se movió otra vez durante la promoción: su puntero ya no nombra `{ $expected }`
cycle-promote-unreadable = el almacén de `prod` no se puede usar: { $detail }
cycle-shared-table = el modelo `{ $model }` escribiría la tabla física `{ $physical }`, que nombra el manifiesto actual de `prod`; solo `prod` la escribe
cycle-scratch = no se puede usar la carpeta temporal en `{ $path }`: { $message }
cycle-work = no se puede usar un candidato en `{ $path }`: { $message }
cycle-extraction = falló la extracción: { $detail }
cycle-raw-snapshot = no se puede leer la instantánea de raw: { $detail }
cycle-step = falló el paso: { $detail }
cycle-no-work = error interno: el plan calcula `{ $detail }`, pero no se le dio trabajo
cycle-panicked = error interno: el paso de `{ $detail }` se interrumpió
cycle-run-id = error interno: el identificador de ejecución `{ $detail }` no es un solo componente simple de una ruta
cycle-unordered = error interno: el paso de `{ $detail }` lee un paso que nunca terminó
cycle-invalid = el proyecto tiene errores en { $value } { $value ->
    [one] archivo
   *[other] archivos
  }
cycle-invalid-selector = `{ $given }` no es un selector: { $reason }
cycle-unknown-name = { $kind ->
        [source] el origen
        [step] el paso
       *[model] el modelo
    } `{ $given }` no existe{ terms-did-you-mean }
cycle-no-database = no hay un DuckDB disponible: no existe una carpeta de caché del usuario para sus extensiones
cycle-cycle-unreadable = no se puede leer el proyecto: { $detail }
cycle-internal = error interno: { $detail }
cycle-limit = la ejecución se detuvo en su límite `{ $limit }` de { $value } { $unit ->
        [rows] filas
        [bytes] bytes
       *[ms] ms
    }: llegó a { $reached } { $unit ->
        [rows] filas
        [bytes] bytes
       *[ms] ms
    }
cycle-model-time = el paso de `{ $model }` se detuvo en su límite `wall_time` de { $value } ms: llegó a { $reached } ms
cycle-tree-not-json = el analizador de SQL devolvió un árbol que no es JSON: { $error }
cycle-type-not-refused = la columna `{ $column }` de `{ $name }` tiene el tipo `{ $data_type }`, que ninguna comprobación rechazó
cycle-model = el modelo `{ $name }`
cycle-quoted = `{ $name }`
cycle-type-not-carried = { $owner }: la columna `{ $column }` tiene el tipo `{ $data_type }`, que una ejecución no puede transportar
cycle-type-not-held = `{ $path }`: la columna `{ $name }` del modelo `{ $model }` tiene el tipo `{ $data_type }`, que el resultado de un modelo no puede tener; selecciona { $change }
cycle-no-source = no hay un origen `{ $name }`
cycle-source-no-location = el origen `{ $name }` no tiene `location`
cycle-source-no-connection = el origen `{ $name }` no tiene conexión
cycle-source-refused = origen `{ $name }`: { $error }
cycle-extracts = esta versión de Mergus extrae archivos, PostgreSQL y DuckDB
cycle-no-model = no hay un modelo `{ $name }`
cycle-no-raw-zone = el proyecto no tiene una zona raw
cycle-not-a-reference = `{ $secret }` no es una referencia de secreto
cycle-read-in-place = `{ $path }` lee `{ $input }`, que raw no contiene: su origen se lee en su sitio
cycle-no-python-located = `{ $path }` es un paso de Polars, pero no se encontró ningún Python
cycle-no-raw-columns = raw no tiene columnas de `{ $name }`, que un paso lee
cycle-no-step-in = `{ $path }` no tiene un paso `{ $name }`
cycle-no-value = `{ $path }`: no hay un valor de `{ $name }`
cycle-cloud-gold = esta versión no puede leer los manifiestos de un gold `cloud`
cycle-schema-not-json = su documento `catalog_schema` no es JSON: { $error }
cycle-not-a-snapshot = la instantánea fijada `{ $snapshot }` de `{ $table }` no es una instantánea de DuckLake
cycle-of = `{ $name }`: { $error }
cycle-no-count = `{ $table }` no devolvió ninguna cantidad
cycle-gold-not-attached = el gold no está conectado
cycle-not-stored = su resultado no se puede guardar en `intermediate.{ $table }`: { $message }
cycle-clock = el reloj está fuera de rango
cycle-computed-too = `{ $model }` también se calcula: `{ $reader }` lo necesita y no tiene un resultado actual
cycle-not-selected = el modelo `{ $model }` está publicado y no seleccionado, y no hay a mano un resultado con su huella actual; `{ $reader }` lo necesita: selecciónalo también, con `+{ $reader }`
cycle-result-of = el resultado del modelo `{ $model }`: { $error }
cycle-its-tree-not-json = su árbol no es JSON: { $error }
cycle-no-python = no hay Python
cycle-model-step = modelo `{ $model }`, paso `{ $step }`: { $message }
cycle-step-of = modelo `{ $model }`, paso `{ $step }`
cycle-never-loaded = { $reads }: `{ $input }` nunca se cargó, y una vista previa no carga nada; ejecuta antes `mergus run { $model }`
cycle-no-step = no hay un paso `{ $name }`
cycle-prod-no-gold = `prod` no tiene gold
cycle-mixed-run = la ejecución reutiliza las entradas de `prod` de { $reused } y calcula { $computed }; hasta la fase 0.13 una ejecución así no publica nada: sus resultados quedan como candidatos en work
cycle-no-entry = el manifiesto no tiene una entrada para `{ $model }`
cycle-no-pin = `{ $name }` no tiene una instantánea fijada
cycle-no-result = no hay un resultado para `{ $name }`
cycle-not-written = no se escribió
cycle-rows-first = tiene filas antes que su esquema
cycle-model-input = modelo `{ $model }`, entrada `{ $input }`: { $message }
cycle-already-running = `la ejecución ya está en curso` ya existe o cambió desde que se leyó
cycle-select-every = sin selección: todos los modelos
cycle-select-no-model = no nombra ningún modelo
cycle-select-plus = `+` solo va al principio o al final
cycle-select-no-value = el método no tiene valor
cycle-select-methods = los métodos son `tag:`, `source:` y `path:`
cycle-select-upstream = aguas arriba de `{ $name }`
cycle-select-downstream = aguas abajo de `{ $name }`
cycle-select-named = nombrado
cycle-select-tag = tiene la etiqueta `{ $tag }`
cycle-select-source = lee el origen `{ $source }`
cycle-select-path = está bajo `{ $path }`
cycle-select-changed = cambió: no hay un resultado de `prod` disponible
cycle-not-utf8 = no es UTF-8
cycle-no-python-reads = ningún Python lee los pasos de `{ $path }`
cycle-use = Usa `{ $closest }`.
cycle-hint-unique = Cambia el nombre de uno de los dos archivos para que cada nombre de modelo sea único.
cycle-hint-rename = Ponle el nombre válido que sugiere el mensaje.
cycle-hint-secret = Guarda el valor en un almacén de secretos y haz referencia a él como `{"{"} secret = "<name>" {"}"}`.
cycle-hint-run = Ejecuta `{ $command }`.
cycle-bring-back = Vuelve a llevar la carpeta completa del almacén de { $zone } a `{ $folder }`.
cycle-put-back = Devuelve los datos del almacén de { $zone } a `{ $remembered }`.
cycle-store-refused = el almacén de { $zone } `{ $location }` no se puede usar: { $error }
