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
command-not-a-secret-name = `{ $argument }` recibe el nombre de un secreto, no la conexión que guarda
command-invalid-reason = el motivo de `--reason` debe tener un texto de como máximo { $limit } caracteres
command-missing-argument = `{ $command }` necesita el argumento `{ $argument }`

command-hint-use = Usa `{ $closest }`.
command-hint-write-value = Escribe el valor después de `{ $option }`.
command-hint-give-once = Da `{ $option }` una sola vez.
command-hint-reason = Da a `--reason` un texto de 1 a { $limit } caracteres que no sean solo espacios.
command-hint-remove = Quita `{ $given }`.
command-hint-remove-one = Quita `{ $first }` o `{ $second }`.
command-hint-secret = Da solo el nombre y escribe el valor en la entrada estándar.
command-hint-secret-name = Guarda la conexión con `mergus secret set <name>`, que la lee de la entrada estándar, y da ese nombre.
command-hint-schema = Nombra un comando o da `--all`.
command-hint-lineage = Da `--upstream` o `--downstream`.
command-hint-give = Da `{ $argument }`.
command-hint-from-zero = Da un entero desde 0, como `3`.
command-hint-duration = Da un entero positivo y `s`, `m` o `h`, como `30m`.
command-hint-version = Da el número de una versión, como `41`, una fecha, como `2026-11-22`, o una hora RFC 3339 con desfase, como `2026-11-22T10:00:00Z`. `mergus versions` las lista.
command-hint-time = Da una hora RFC 3339 con desfase, como `2026-11-22T10:00:00Z`.
command-hint-port = Da un puerto del 1 al 65535, como `4173`.
command-hint-base = Da una dirección `https`, como `https://mergus.example.com`.
command-hint-positive = Da un entero positivo, como `1000`.
command-summary-add-source = Crea un archivo de origen que hace referencia a su conexión como un secreto.
command-summary-audit = Muestra el manifiesto, la versión, la calidad y las cargas de origen que tenía una tabla en un momento.
command-summary-audit-verify = Verifica las cadenas de hashes del registro de auditoría y de los manifiestos de un entorno.
command-summary-backfill = Recalcula los períodos de un modelo en un rango de fechas.
command-summary-backup-verify = Comprueba una copia del proyecto y de sus almacenes hecha mientras nada estaba en marcha.
command-summary-dev = Vigila el proyecto: tras cada guardado, lo comprueba y muestra las filas de los modelos guardados; no publica nada.
command-summary-declare = Escribe el borrador de la declaración de un modelo o de una tabla cargada, o muestra lo que le falta a la que ya existe.
command-summary-diff = Compara los manifiestos actuales de dos entornos: modelos, esquema, barrera de esquema, filas, pruebas y costo.
command-summary-doctor = Muestra el origen de cada ajuste y dónde se resuelve cada referencia de secreto, nunca su valor; con `--source`, comprueba los índices de ese origen.
command-summary-explain = Explica un código de error, o un modelo y sus opciones efectivas.
command-summary-fmt = Escribe cada modelo SQL del proyecto en su única forma canónica.
command-summary-init = Crea un proyecto en la carpeta actual.
command-summary-lineage = Muestra el linaje de un modelo o de una columna, con la versión de la que vino cada nodo.
command-summary-load = Carga las tablas de los orígenes, o las que se nombran, sin calcular ningún modelo.
command-summary-ls = Lista los modelos seleccionados y por qué se selecciona cada uno.
command-summary-new-model = Crea un archivo de modelo con un ejemplo mínimo.
command-summary-plan = Escribe el plan de los modelos seleccionados; no ejecuta nada.
command-summary-preview = Muestra las filas de un paso de un modelo, calculadas en work sobre todas las filas de sus entradas; no publica nada.
command-summary-promote = Apunta `prod` al manifiesto actual de un entorno que escribe en el almacén de `prod`.
command-summary-python-install = Crea el entorno administrado de Python de los pasos de Polars, para que el trabajo posterior no necesite red.
command-summary-python-remove = Borra el entorno administrado de Python y el `uv` descargado.
command-summary-python-status = Muestra el entorno administrado de Python: su ruta, sus versiones, su tamaño y los modelos que lo necesitan.
command-summary-rollback = Devuelve un entorno a su manifiesto anterior.
command-summary-run = Calcula los modelos seleccionados, los prueba y publica sus tablas gold.
command-summary-run-status = Muestra cómo va una ejecución, o espera a que termine.
command-summary-schedule = Lleva la programación de un entorno: inicia sus ejecuciones cuando los datos deben estar frescos o se activa un disparador.
command-summary-schedule-pause = Deja de iniciar ejecuciones programadas hasta `schedule resume`.
command-summary-schedule-resume = Vuelve a iniciar ejecuciones programadas tras una pausa o el freno de emergencia.
command-summary-schedule-status = Muestra qué hará después la programación y por qué.
command-summary-schema = Muestra en JSON la descripción de un comando, o de todos.
command-summary-secret-set = Guarda en el llavero un secreto leído de la entrada estándar.
command-summary-status = Muestra cada tabla del manifiesto actual como sana, con advertencia o con fallos, y por qué.
command-summary-test = Prueba los ejemplos de los modelos seleccionados con las filas que dan; no lee ninguna tabla ni publica nada.
command-summary-ui = Sirve la interfaz del proyecto en un navegador hasta Ctrl-C; quien abra su dirección puede ver y hacer todo, como tú.
command-summary-validate = Comprueba la estructura y la configuración del proyecto.
command-summary-versions = Lista las versiones del almacén: cuándo se escribió cada una, para qué y quién.
command-summary-why = Explica la última decisión sobre un modelo: se ejecutó, se omitió, falló o espera, y por qué.
command-purpose-target-env = El entorno al que se promueve.
command-purpose-add-source-name = El nombre del origen.
command-purpose-new-model-name = El nombre del modelo.
command-purpose-secret-set-name = El nombre del secreto.
command-purpose-promote-source-env = El entorno cuyo manifiesto recibe `prod`.
command-purpose-rollback-source-env = El entorno que vuelve atrás.
command-purpose-preview-limit = El máximo de filas que se muestran.
command-purpose-ui-env = El entorno que se muestra primero.
command-purpose-ui-json = Muestra la dirección en JSON.
command-purpose-port = El puerto en el que escuchar, solo en este equipo; uno libre si no se da.
command-purpose-no-open = No abre ningún navegador.
command-purpose-ui-lang = El idioma que se muestra primero.
command-purpose-lang = El idioma del texto para una persona.
command-purpose-manifest = Muestra las piezas de la interfaz, para quien la aloja; necesita `--base`.
command-purpose-base = La dirección `https` en la que quien la aloja llega a la API.
command-purpose-all = Muestra todos los comandos.
command-purpose-gold = El esquema gold en el que se publica el modelo.
command-purpose-data = La carpeta de los archivos de datos.
command-purpose-name = El nombre del proyecto; el de la carpeta si no se da.
command-purpose-catalog-secret = El secreto con la conexión a PostgreSQL, para el catálogo; sin él, SQLite.
command-purpose-files = La carpeta de lo que no es una tabla.
command-purpose-encrypted = Si se cifran los archivos de datos.
command-purpose-py = Escribe un modelo de Polars.
command-purpose-sql = Escribe un modelo SQL, igual que sin esta opción.
command-purpose-argument = Un código de error, o el nombre de un modelo.
command-purpose-command = El nombre de un comando.
command-purpose-check = Falla si un archivo cambiaría; no escribe nada.
command-purpose-directory = La carpeta de la copia.
command-purpose-dry-run = Muestra lo que cambiaría; no escribe nada.
command-purpose-env = El entorno en el que se trabaja.
command-purpose-exclude = Los modelos que se dejan fuera de la selección.
command-purpose-force-schema = Publica a pesar de la barrera de esquema; necesita `--reason`.
command-purpose-from = La primera fecha que se calcula, `YYYY-MM-DD`.
command-purpose-from-env = El entorno desde el que se compara.
command-purpose-idempotency-key = Ejecuta como mucho una vez para esta clave y estos argumentos.
command-purpose-json = Muestra los eventos en JSON.
command-purpose-max-parallel = El máximo de pasos que se ejecutan a la vez.
command-purpose-model = El nombre del modelo.
command-purpose-offset = Las filas que se saltan antes de la primera que se muestra.
command-purpose-project = La carpeta del proyecto, en lugar de la que se encuentra desde aquí.
command-purpose-quiet = Muestra solo los errores.
command-purpose-reason = Por qué se fuerza la barrera de esquema, o por qué se sigue sin una tabla.
command-purpose-retries-left = Los reintentos que siguen a esta ejecución.
command-purpose-run-id = La ejecución que se muestra.
command-purpose-selection = Los modelos que se seleccionan: nombres, `tag:<tag>`, `path:<path>`; todos si no se da.
command-purpose-source = El origen cuyos índices se comprueban.
command-purpose-step = El paso que se muestra; el último si no se da.
command-purpose-timeout = Cuánto se espera, como `30s`, `10m` o `2h`.
command-purpose-to = La última fecha que se calcula, `YYYY-MM-DD`.
command-purpose-to-env = El entorno con el que se compara.
command-purpose-verbose = Añade una línea por etapa.
command-purpose-wait = Espera a que termine la ejecución.
command-purpose-yes = No pide confirmación.
command-purpose-at = La hora que se audita, con su desfase, como `2026-01-31T23:59:59Z`.
command-purpose-version-at = La versión del almacén que se lee, por su número, una fecha como `2026-01-31` o una hora como `2026-01-31T10:00:00Z`.
command-purpose-versions-limit = El máximo de versiones que se listan.
command-purpose-versions-table = La tabla cuyas versiones se listan; sin ella, las de todo el almacén.
command-purpose-loaded = Una tabla, como `raw.orders`, o una conexión que se carga; sin ninguna, todas.
command-purpose-without = Una tabla sin la que se sigue en esta ejecución: se usan sus filas de antes.
command-purpose-declared = La tabla, como `gold.sales`, o el archivo con su código.
command-purpose-accept = Una tabla cuyo cambio, que rompe a quien la lee, se acepta en esta ejecución.
command-purpose-table = La tabla publicada, `gold.<schema>.<table>`.
command-purpose-demo = Añade un origen pequeño y modelos que se ejecutan.
command-purpose-downstream = Muestra lo que se calcula a partir de él.
command-purpose-target = Un modelo, o `<model>.<column>`.
command-purpose-upstream = Muestra a partir de qué se calcula.
command-purpose-max-wall-time = Detiene la ejecución tras este tiempo, como `30m` o `2h`.
command-purpose-max-rows-written = Detiene la ejecución cuando escribe más filas.
command-purpose-max-bytes-scanned = Detiene la ejecución cuando lee más bytes de raw.
command-help-all =
    Uso: { $product } <command> [<arguments>]
    
    Comandos:
    { $commands }
    
    Ejecuta `{ $product } <command> --help` para ver los argumentos de uno, o `{ $product } { $version }` para ver la versión.
command-help-required = { $purpose } Obligatorio.
command-help-default = { $purpose } Predeterminado: `{ $default }`.
command-value-number = número
command-value-selection = selección
command-value-text = valor
command-help-one =
    Uso: { $usage } [<options>]
    
    { $summary }
    
    Opciones:
    { $options }
command-help-with-arguments =
    Uso: { $usage } [<options>]
    
    { $summary }
    
    Argumentos:
    { $arguments }
    
    Opciones:
    { $options }
command-help-optional = [{ $argument }]
command-help-option = { $name } <{ $value }>
command-summary-catalog-move = Mueve el catálogo y el historial de Mergus entre SQLite y PostgreSQL; los datos se quedan donde están.
command-summary-catalog-open = Escribe las líneas que abren el almacén en DuckDB y en Python.
command-purpose-catalog-to = El tipo de catálogo al que se mueve.
command-summary-mv = Da otro nombre a una tabla, en todos los archivos que la nombran y en el almacén.
command-purpose-mv-table = La tabla, `<schema>.<table>`.
command-purpose-new-name = El nombre que toma, `<schema>.<table>`.
command-the-flag = la opción `{ $flag }`
command-the-variable = la variable `{ $name }`
command-file = `{ $file }`
command-the-default = el valor predeterminado
command-not-utf8 = no es UTF-8
command-problems = { $problems }
command-not-a-table = no es una tabla
command-unknown-key = clave desconocida `{ $key }`; la única clave es `{ $only }`
