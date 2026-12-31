# The texts of `mergus-cycle` (MG-REQ-1318).

cycle-never-published = el entorno `{ $environment }` nunca publicó: no tiene un manifiesto actual
cycle-unreadable = el entorno `{ $environment }` no se puede comparar: { $reason }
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
        [table] la tabla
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
cycle-type-not-refused = la columna `{ $column }` de `{ $name }` tiene el tipo `{ $data_type }`, que ninguna comprobación rechazó
cycle-no-source = no hay un origen `{ $name }`
cycle-source-no-location = el origen `{ $name }` no tiene `location`
cycle-source-no-connection = el origen `{ $name }` no tiene conexión
cycle-source-refused = origen `{ $name }`: { $error }
cycle-extracts = esta versión de Mergus extrae archivos, PostgreSQL y DuckDB
cycle-no-model = no hay un modelo `{ $name }`
cycle-no-python-located = `{ $path }` es un paso de Polars, pero no se encontró ningún Python
cycle-no-step-in = `{ $path }` no tiene un paso `{ $name }`
cycle-schema-not-json = su documento `catalog_schema` no es JSON: { $error }
cycle-not-a-snapshot = la instantánea fijada `{ $snapshot }` de `{ $table }` no es una instantánea de DuckLake
cycle-of = `{ $name }`: { $error }
cycle-no-count = `{ $table }` no devolvió ninguna cantidad
cycle-gold-not-attached = el gold no está conectado
cycle-not-there-yet = `{ $table }` todavía no estaba en la versión { $version } del almacén
cycle-no-version = el almacén no tiene la versión `{ $given }`: la más antigua que conserva es la { $oldest }, de { $at }
cycle-no-version-yet = el almacén no tiene la versión `{ $given }`: todavía no se escribió nada en él
cycle-list-versions = `mergus versions` lista las versiones que conserva el almacén.
cycle-not-stored = su resultado no se puede guardar en `intermediate.{ $table }`: { $message }
cycle-clock = el reloj está fuera de rango
cycle-computed-too = `{ $model }` también se calcula: `{ $reader }` lo necesita y no tiene un resultado actual
cycle-not-selected = el modelo `{ $model }` está publicado y no seleccionado, y no hay a mano un resultado con su huella actual; `{ $reader }` lo necesita: selecciónalo también, con `+{ $reader }`
cycle-result-of = el resultado del modelo `{ $model }`: { $error }
cycle-its-tree-not-json = su árbol no es JSON: { $error }
cycle-no-python = no hay Python
cycle-model-step = modelo `{ $model }`, paso `{ $step }`: { $message }
cycle-no-step = no hay un paso `{ $name }`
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
cycle-use = Usa `{ $closest }`.
cycle-hint-rename = Ponle el nombre válido que sugiere el mensaje.
cycle-hint-secret = Guarda el valor en un almacén de secretos y haz referencia a él como `{"{"} secret = "<name>" {"}"}`.
cycle-hint-run = Ejecuta `{ $command }`.
cycle-bring-back = Vuelve a llevar la carpeta completa del almacén a `{ $folder }`.
cycle-put-back = Devuelve los datos del almacén a `{ $remembered }`.
cycle-store-refused = el almacén `{ $location }` no se puede usar: { $error }
cycle-place-in-code = `{ $key }` es `{ $place }`, dentro de `code/`, que solo guarda código y va a Git
cycle-move-out-of-code = Indica otra carpeta, o quita la clave para usar la del proyecto.
cycle-network-catalog = el catálogo del almacén está en `{ $place }`, una carpeta de la red ({ $kind }): SQLite puede perder datos ahí
cycle-keep-catalog-here = Deja `[warehouse] location` en una carpeta de este equipo; `data` puede seguir en la red. O guarda el catálogo en PostgreSQL con `[warehouse] catalog`.
cycle-network-folder = `{ $key }` es `{ $place }`, una carpeta de la red ({ $kind }): una carga es más lenta ahí, y se detiene cuando la red falla
cycle-place-not-writable = Mergus no puede escribir en `{ $place }`, el lugar de `{ $key }`: { $error }
cycle-place-is-a-file = `{ $file }` es un archivo, donde debe haber una carpeta
cycle-let-mergus-write = Da permiso de escritura ahí a tu usuario, o indica otra carpeta.
cycle-place-of-another-project = `{ $place }` es del proyecto `{ $other }`, y este es `{ $name }`
cycle-name-of-a-person = el almacén ya tiene `{ $name }`, que no hizo Mergus, así que el proyecto no puede usar ese nombre
cycle-free-the-name = Dale otro nombre a lo que crea `{ $name }` en el proyecto, o renombra o borra lo que el almacén tiene con ese nombre si nadie lo necesita.
cycle-choose-another-place = Indica otro lugar en `code/project.toml`. Si es el mismo proyecto con un nombre nuevo, vuelve a poner `name = "{ $other }"`.
cycle-say-the-same-encryption = Escribe `encrypted = { $encrypted }` en `[warehouse]`: un almacén está cifrado, o no, desde su primera tabla.
cycle-store-not-connected = PostgreSQL no abrió el almacén con esta conexión
cycle-no-project-name = la tabla `mergus.project` del almacén no contiene texto
cycle-not-told = DuckDB no puede calcular la consulta. No se muestra lo que dice, porque el modelo lee o entrega datos personales y podría contener un valor
cycle-not-computed = DuckDB no puede calcular la consulta: { $error }
cycle-python-not-told = falló el paso `{ $step }` de `{ $model }`. No se muestra lo que dice Python, porque el modelo lee o entrega datos personales y podría contener un valor
cycle-missing = { $message }. `{ $table }` { $days ->
    [0] falla desde hoy
    [one] falla desde hace 1 día
   *[other] falla desde hace { $days } días
    }, así que no se calculó ningún modelo: los reportes muestran los datos del { $date }
cycle-missing-first = { $message }. `{ $table }` { $days ->
    [0] falla desde hoy
    [one] falla desde hace 1 día
   *[other] falla desde hace { $days } días
    }, así que no se calculó ningún modelo
cycle-used-older = { $message }. Los modelos usan las filas de `{ $table }` del { $date }
cycle-left-failing = `{ $table }` no se cargó en una ejecución anterior, y esta no la carga
cycle-never-loaded = `{ $table }` nunca se cargó, así que no hay filas suyas con las que seguir
