# The texts of `mergus-engine-polars` (MG-REQ-1318).

engine-polars-step-failed = modelo `{ $model }`, paso `{ $step }`: { $failure }
engine-polars-load-failed = modelo `{ $model }`, el archivo `{ $file }` no se cargó: { $kind }: { $message }; corrige el archivo
engine-polars-polars-missing = modelo `{ $model }`, paso `{ $step }`: el Python de los pasos de Polars no puede importar `polars` ({ $kind }: { $message }); ejecuta `mergus python install`, o instala polars en el intérprete de `[python] interpreter` si está definido
engine-polars-invalid-name = `{ $name }` no puede dar nombre a una carpeta dentro de la carpeta de trabajo de la ejecución
engine-polars-child = modelo `{ $model }`: falló el proceso hijo de Python: { $reason }
engine-polars-cancelled = se canceló el modelo
engine-polars-exception = { $kind }: { $message }
engine-polars-not-lazy-frame = devolvió un `{ $returned }`, no un LazyFrame

engine-polars-no-schema = no dio un esquema
engine-polars-exchange-stopped = el intercambio se detuvo
engine-polars-exit-code = código de salida { $code }
engine-polars-stopped = se detuvo con { $code }: { $code2 }
engine-polars-pipe = la tubería del proceso hijo de Python: { $error }
engine-polars-unknown-frame = envió un mensaje desconocido
engine-polars-no-input = no hay una entrada `{ $name }`
engine-polars-schema-changed = su resultado cambió de esquema
engine-polars-exchange-failed = falló su intercambio: { $reason }
engine-polars-nanoseconds = una hora del resultado tiene nanosegundos, que ninguna ejecución transporta: usa `dt.truncate("1us")` o `cast(pl.String)`
engine-polars-a-signal = una señal
