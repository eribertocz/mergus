# The texts of `mergus-cli` (MG-REQ-1318).
cli-warning = advertencia
cli-error = error
cli-why = causa: { $why }
cli-fix = arreglo: { $fix }
cli-more = más: { $command }
cli-standard-output = la salida estándar
cli-standard-error = el error estándar
cli-stage = etapa { $number }: { $milliseconds } ms
cli-output-not-written = no se puede escribir la salida: { $error }
cli-row = { $parts }
cli-none = ninguno
cli-never = nunca
cli-copy-whole = La copia en { $directory } está completa y se puede leer.
cli-ran = run: { $computed } calculados, { $skipped } omitidos; no se publicó nada, los resultados se guardan para la próxima ejecución
cli-ran-unchanged = run: 0 calculados, { $skipped } omitidos; no cambió nada, no se escribió nada
cli-ran-published = run: { $computed } calculados, { $skipped } omitidos; se publicó el manifiesto { $manifest }
cli-loaded = load: se cargó { $tables }
cli-would-load = load: se cargaría { $tables }; no se cambió nada
cli-loaded-none = load: el proyecto no tiene tablas que cargar
cli-promoted = promote: el manifiesto { $source } de `{ $environment }` es ahora el manifiesto { $manifest } de `prod`, que apunta a { $tables } tablas
cli-would-promote = promote: `prod` apuntaría a las { $tables } tablas del manifiesto { $source } de `{ $environment }`; no se cambió nada
cli-audit-entries = auditoría: { $count ->
        [one] 1 entrada
       *[other] { $count } entradas
    }
cli-audit-manifests = manifiestos de { $environment }: { $count ->
        [one] 1 manifiesto
       *[other] { $count } manifiestos
    }
cli-schedule-paused = la programación de `{ $environment }` está en pausa
cli-schedule-resumed = la programación de `{ $environment }` se reanudó
cli-setting = { $name }: { $value } ({ $origin })
cli-secret = { $name }: { $origin ->
        [environment] entorno { $key }
        [keychain] llavero { $key }
        [file] archivo { $key }
        [missing] falta
       *[other] { $origin }
    }
cli-python-removed = { $count ->
        [one] 1 modelo tiene un paso de Polars: el entorno se descarga de nuevo cuando se ejecute
       *[other] { $count } modelos tienen un paso de Polars: el entorno se descarga de nuevo cuando se ejecute uno de ellos
    }
cli-python-installed = entorno: instalado
cli-python-not-installed = entorno: no instalado
cli-python-path = ruta: { $path }
cli-python-version = python: { $version }
cli-polars-version = polars: { $version }
cli-python-size = tamaño: { $bytes } bytes
cli-python-models = modelos con un paso de Polars: { $count }
cli-next-steps = Próximos pasos:
cli-would-roll-back = rollback: `{ $environment }` retiraría el manifiesto { $withdrawn } y apuntaría al manifiesto { $current }, publicado el { $published_at }; no se cambió nada
cli-rolled-back = rollback: `{ $environment }` retiró el manifiesto { $withdrawn } y apunta al manifiesto { $current }, publicado el { $published_at }
cli-run = Ejecución: { $run_id }
cli-run-status = Estado: { $status }
cli-run-step = Paso: { $model } ({ $id })
cli-run-exit-code = Código de salida: { $code }
cli-run-timed-out = Se agotó el tiempo
cli-at-manifest = manifiesto { $manifest }  publicado { $published_at }
cli-at-withdrawn = retirado después
cli-at-table = tabla { $table }  física { $physical }
cli-at-freshness = frescura
cli-at-quality = calidad
cli-at-health = salud
cli-at-no-tests = pruebas: no conservadas
cli-at-no-loads = cargas: no conservadas
cli-at-test = prueba { $test }
cli-at-load = carga { $table }
cli-diff-models = Modelos
cli-diff-schema = Esquema
cli-diff-schema-gate = Barrera de esquema
cli-diff-rows = Filas
cli-diff-tests = Pruebas
cli-diff-cost = Costo
cli-diff-from = desde  { $hash }
cli-diff-to = hasta  { $hash }
cli-diff-hashes-differ = los hashes del modelo son distintos
cli-diff-hashes-equal = los hashes del modelo son iguales
cli-diff-shared = compartidas { $shared }, otras { $others }, recalcular las otras tardó { $duration } ms
cli-diff-row-count = { $count } filas
cli-model = modelo: { $model }
cli-model-identifier = identificador: { $identifier }
cli-model-file = archivo: { $file }
cli-model-inputs = entradas: { $inputs }
cli-model-read-by = leído por: { $models }
cli-model-options = opciones:
cli-model-option = { $indent }{ $name } = { $value }
cli-option-list = [{ $values }]
cli-value-from = { $value } ({ $origin })
cli-origin-convention = convención
cli-origin-default = predeterminado
cli-load = carga { $run_id }
cli-load-finished = carga { $run_id } terminada { $finished_at }
cli-load-rows = carga { $run_id }, { $rows } filas
cli-load-finished-rows = carga { $run_id } terminada { $finished_at }, { $rows } filas
cli-note = ({ $note })
cli-selected = { $model }: { $reasons }
cli-plan = plan { $id }: { $file }
cli-plan-extracted-first = { $model }: una ejecución extrae antes sus orígenes y puede calcularlo
cli-plan-stale = aguas arriba desactualizado: { $model }; inclúyelo con `{ $include }`
cli-plan-raw-off = origen { $source }: raw = false
cli-plan-raw-retention = retención de raw: { $retention }
cli-preview = modelo `{ $model }`, paso `{ $step }`: { $rows } { $rows ->
    [one] fila
   *[other] filas
  }
cli-preview-at = sobre la versión { $number } del almacén, de { $at }
cli-version = { $number }  { $at }  { $reason }  por { $by }, ejecución { $run }
cli-version-elsewhere = { $number }  { $at }  escrita por otro programa
cli-version-elsewhere-by = { $number }  { $at }  escrita por otro programa, por { $by }
cli-versions-none = Ninguna versión del almacén.
cli-preview-no-row = no se muestra ninguna fila después de { $offset }
cli-preview-rows = filas { $first } a { $last }
cli-schedule-trigger = disparador { $name } ({ $kind }): próximo { $next }, última activación { $last }
cli-schedule-table = tabla { $model } (fresh { $fresh }): antigüedad { $age }, le toca { $due_at }
cli-scheduler-running = programador: en marcha
cli-scheduler-not-running = programador: detenido
cli-schedule-is-paused = en pausa: { $reason }
cli-schedule-not-paused = en pausa: no
cli-schedule-failed-runs = ejecuciones fallidas: { $count }
cli-schedule-lease = reserva: ejecución { $run_id } de `{ $command }` en `{ $host }` hasta { $until }
cli-schedule-run = ejecución en curso: { $run_id }
cli-schedule-pending = pendiente desde { $since }: { $reasons }
cli-schedule-pending-loads = cargas pendientes: { $names }
cli-schedule-retry = reintento a las { $at }, quedan { $left }
cli-health = { $state }
cli-older = `{ $table }` es del { $date }
cli-lineage-none = sin linaje: { $cause }
cli-lineage-partial = linaje parcial: { $cause }
cli-missing = raw no está completo: `{ $table }` { $days ->
    [0] falla desde hoy
    [one] falla desde hace 1 día
   *[other] falla desde hace { $days } días
    }
cli-missing-code = raw no está completo: `{ $table }` { $days ->
    [0] falla desde hoy
    [one] falla desde hace 1 día
   *[other] falla desde hace { $days } días
    } ({ $code })
cli-raw-of = los informes muestran los datos del { $date }
cli-plan-unchanged = nada cambió: no hay ningún modelo por calcular
cli-why-decision = decisión: { $decision }
cli-why-unchanged = nada cambió: su resultado es el de sus entradas y su código
cli-why-run = ejecución: { $run_id }
cli-why-reasons = motivos: { $reasons }
cli-why-changed = entradas que cambiaron: { $inputs }
cli-why-error = error: { $code }
cli-why-held = retenido por: { $by }
cli-why-due = le toca: { $at }
cli-why-fresh = fresh: { $fresh }
cli-why-age = antigüedad: { $age }
cli-why-data = datos a: { $at }
cli-why-source = origen { $source }.{ $table }: cargado { $loaded_at }, marca de avance tras { $watermark }
cli-catalog-stays = El catálogo de este proyecto ya es de ese tipo.
cli-former-catalog = El anterior se guarda como { $place }. Mergus no lo lee; bórralo cuando quieras.
cli-catalog-moved = El proyecto usa el catálogo nuevo. Ejecuta `mergus run` para escribir su lugar en los documentos publicados, y reinicia `mergus schedule` y `mergus ui` si están abiertos.
cli-store-of-a-server = Cada lector se conecta con su propio usuario: define PGUSER y PGPASSWORD, o usa un archivo de contraseñas.
cli-table-renamed = `{ $from }` es `{ $to }`
cli-example-met = `{ $model }`, ejemplo `{ $name }`: se cumple
cli-example-not-met = `{ $model }`, ejemplo `{ $name }`: no se cumple
cli-examples = { $met } de { $all } ejemplos se cumplen
cli-declared = declare: escrito
cli-declared-nothing = declare: la declaración dice todo lo que se sabe; no se cambió nada
