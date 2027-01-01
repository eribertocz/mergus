# The texts of `mergus-schedule`: why the scheduler cannot go on (MG-REQ-1318).

schedule-running = ya hay un programador de `{ $environment }` en marcha en `{ $host }` con el identificador de proceso { $pid }
schedule-state = no se puede usar el estado de la programación: { $detail }
schedule-start = no se pudo iniciar la ejecución: { $detail }
schedule-no-freshness = no se puede leer la frescura de las tablas gold: { $message }
schedule-no-tables = no se pueden leer las tablas gold: { $message }
schedule-incident-later = el incidente del freno de emergencia se registra en la próxima vuelta: { $message }
schedule-breaches-later = los incumplimientos se comprueban de nuevo en la próxima vuelta: { $message }
schedule-no-project = no se puede leer el proyecto: { $message }
schedule-started = ejecución iniciada (el entorno completo): { $reasons }
schedule-started-selection = ejecución iniciada ({ $selection }): { $reasons }
schedule-loading = cargas iniciadas (todas las tablas): { $reasons }
schedule-loading-some = cargas iniciadas ({ $selection }): { $reasons }
schedule-ended = la ejecución terminó con el código de salida { $code }
schedule-ended-by-signal = la ejecución terminó sin código de salida: la terminó una señal
schedule-retry-planned = reintento previsto a las { $at }, con { $left } reintentos después de él
schedule-braked = en pausa por el freno de emergencia tras { $count } ejecuciones seguidas cuyos modelos fallaron; raw se sigue cargando; ejecuta `mergus schedule resume` cuando su causa esté corregida
schedule-paused = en pausa por `mergus schedule pause`
schedule-is = la programación está { $reason }
schedule-not-changed = su estado no cambió
schedule-broken = no se pudo leer el estado de la programación de `{ $environment }`; se guarda como el de `{ $environment }.broken` y la programación parte de un estado vacío
schedule-due = a `{ $model }` le toca: fresh `{ $fresh }`
schedule-fired = el disparador `{ $trigger }` se activó a su hora
schedule-found = el disparador `{ $trigger }` encontró datos nuevos en el origen `{ $source }`
schedule-check-failed = disparador `{ $trigger }`: falló la comprobación del origen `{ $source }`: { $message }; se intenta de nuevo en { $every }
schedule-unknown-host = un equipo desconocido
schedule-unknown-pid = desconocido
