# Karu para Windows x64

Barra flotante nativa en Rust. Voz libre **local** con TinyASR de Telegram, modelo INT4 multilingüe en español, Silero VAD y captura WASAPI. Ya no necesita SAPI ni el paquete de reconocimiento de voz de Windows. Descubre aplicaciones/perfiles disponibles y resuelve aperturas localmente; mantiene DeepSeek V4.1 Flash por OpenCode Go para tareas complejas, con confirmaciones.

## Descargar o compilar

En [Karu Windows](https://github.com/owellandry/Karu/actions/workflows/windows.yml) descarga **Karu-Windows-x64** de una ejecución correcta de main. El ejecutable de prueba no está firmado. El modelo y el VAD están embebidos: no se descargan ni se transmiten al activar Voz.

Para compilar en Windows, instala Rust estable y las herramientas C++/SDK de Visual Studio. Desde la raíz:

```powershell
git pull --ff-only origin main
.\tools\preparar-modelos.ps1
cargo test --release --locked
cargo run --release --locked
```

Los pesos oficiales se descargan antes de compilar desde una revisión fija, se verifica SHA-256 y `build.rs` también comprueba los dos archivos completos. No hay acceso de red durante el reconocimiento. En Linux para el replay: `python3 tools/preparar-modelos.py`.

La clave de Go es opcional para la voz y las aperturas locales. Para habilitar las solicitudes complejas:

```powershell
$env:OPENCODE_GO_API_KEY = [Net.NetworkCredential]::new('', (Read-Host 'Clave de OpenCode Go' -AsSecureString)).Password
cargo run --release --locked
```

## Uso

1. Pulsa Voz o **Ctrl+Mayús+Espacio** para activar el micrófono. Karu no escucha al abrirse; la indicación verde y el estado muestran la escucha. Esc o el botón Voz lo apagan. Por privacidad, ocultar la barra también detiene la captura. La escucha continúa entre órdenes mientras está activada y visible.
2. Di una frase libre, por ejemplo «abre Google Chrome». Tras una pausa, aparece el dictado. Cada frase nueva válida **reemplaza** el borrador vocal anterior sin confirmar: no se concatena, no espera en cola y no se ejecuta por sí sola. Si escribes, pegas o editas a mano, ese texto queda protegido hasta que lo borres o envíes; no será sobrescrito por el micrófono.
3. Revisa la frase y pulsa **Enter** o Enviar. Si configuraste Go, el texto confirmado (sea manual o dictado) inicia una tarea con Go. No se envían borradores, voz ni solicitudes antes de este paso. Puedes decir **«confirma esta orden»** inmediatamente después de revisar el dictado visible: solo confirma ese texto y la intervención siguiente, nunca otro borrador. Si llegó otra frase, cambió la edición, se canceló la sesión o la confirmación empezó antes de mostrarse el texto (incluida una marca temporal desconocida), no ejecuta nada. Repite o pulsa Enter. No hay confianza ASR calibrada.
4. Si Go no está configurado, o si pulsas **Ctrl+Enter**, el modo local intenta una apertura exacta única detectada dinámicamente. Una sugerencia aproximada requiere Sí por separado; no se inventan aliases ni se escoge entre candidatos competidores. Un fallo de Go no desencadena automáticamente una apertura local. Al iniciar se descubren recursos del menú Inicio y del registro Windows App Paths (registros de usuario y equipo, vistas 32/64 bits), además de perfiles compatibles con Chromium. Los accesos con argumentos, aplicaciones empaquetadas y perfiles especiales pueden quedar fuera; reinicia tras instalar aplicaciones.
5. Go recibe inicialmente **solo el texto enviado y la definición de herramientas**, usando el modelo rápido por defecto. Durante la tarea, se pregunta antes de revelar nombres del catálogo y de las ventanas; no se adjuntan rutas, títulos de ventanas ni credenciales del equipo. No incluyas secretos en el texto que envías. Las consultas pueden ser complejas sin una gramática precargada. El modelo pide una herramienta, Karu comprueba sus argumentos y permisos, ejecuta localmente cuando corresponde, devuelve evidencia al modelo y espera una respuesta final. El resultado aparece en una tarjeta de la barra, con progreso, evidencia local y texto de Go separados; pulsa el encabezado para avanzar página, Cerrar para plegarlo y la zona de estado para recuperarlo.
6. Para trabajar sobre una ventana, deja el texto revisado en la barra, activa dicha ventana y pulsa **Ctrl+Alt+Espacio**. Esta es una autorización de modo, no permiso automático para transmitir contenido: cada inspección solicita permiso antes de compartir etiquetas de accesibilidad y una captura del área cliente. Cada foco, clic, desplazamiento o edición requiere revisión local explícita. El modo visual no tiene acceso a una captura completa del escritorio ni control libre de terminales. Evita contenido privado. **F8** solicita detener la tarea; la operación actual puede tardar en retornar y una acción ya enviada no se puede deshacer automáticamente. El micrófono local sigue disponible para preparar otro borrador mientras se procesa la tarea; solo se admite una tarea a la vez.

## Agente nativo: modelo, herramientas y verificación

Karu usa el endpoint oficial de [OpenCode Go](https://opencode.ai/docs/console/go/) mediante WinHTTP, con herramientas tipadas de Chat Completions. El modelo inicial es `deepseek-v4.1-flash-fast`; puede seleccionarse explícitamente `deepseek-v4.1-flash` por sesión si tu cuenta lo admite:

```powershell
$env:KARU_GO_MODEL = 'deepseek-v4.1-flash'
cargo run --release --locked
```

No hay cambio automático de modelo, reintentos silenciosos ni llamada de búsqueda externa. Un 403 indica que se debe revisar la suscripción, acceso al modelo o [restricción de región del workspace](https://opencode.ai/docs/console/go/#enable-restricted-models); Karu no modifica esos ajustes. No se han hecho peticiones reales a Go en las pruebas de integración de este cambio.

| Herramienta | Contrato y verificación |
|---|---|
| `list_apps(query)` | Nombres y alias encontrados localmente e IDs opacos estables durante la tarea; sin rutas. Los perfiles solo aparecen en consultas coincidentes. |
| `open_app(app_id)` | Solo IDs descubiertos/revelados por esta tarea. Una apertura exacta que el usuario ya envió no requiere segundo permiso de ejecución; cualquier elección diferente o no inequívoca exige Sí. Comparación de ejecutable, PID/identidad y ventanas visibles antes/después; no afirma éxito visual por aceptar un spawn. |
| `list_windows` | Nombres de aplicaciones de ventanas visibles, IDs temporales ligados al HWND, PID y tiempo de creación del proceso. No se envían títulos. |
| `focus_window(window_id)` | Confirmación local con título; comprueba realmente el destino con GetForegroundWindow. |
| `inspect_ui(window_id)` | Solo en modo visual con permiso individual; etiquetas UI Automation acotadas y JPEG área cliente redimensionado. Sin fallback al escritorio. |
| `click`, `fill`, `click_point`, `scroll` | Solo modo visual, destino/control de una inspección reciente y permiso explícito para cada acción. Se distinguen acciones aceptadas por Windows de efectos comprobados; requiere nueva inspección para determinar el resultado. |

Cada tarea tiene un ID/sesión, hasta seis herramientas y una respuesta final, una llamada por ronda, validación estricta de JSON y correlación del ID de resultado de herramienta. Límite de 2 MiB por petición, 256 KiB de respuesta HTTP, una captura actual de hasta 1,5 MiB y resultados locales acotados. Se detienen acciones idénticas repetidas sin progreso y no se ejecuta código, comandos, argumentos arbitrarios ni rutas inventadas por el modelo. Presupuesto temporal de 180 s entre operaciones; WinHTTP tiene timeouts, y F8 se comprueba antes/después de operaciones síncronas y permisos. Una espera de confirmación o UI Automation no garantiza cancelación inmediata. Los títulos/las etiquetas recibidos de Windows se tratan como datos, no instrucciones.

La evidencia de una apertura puede ser ventana nueva observada, ventana activada observada, ya visible (sin nueva ventana), proceso existente sin ventana, inicio no confirmado o fallo; un perfil de navegador específico no se considera verificado solo por observar una ventana del ejecutable. El modelo no puede atribuir éxito local sin una evidencia independiente en la tarjeta.

## Motor de voz y memoria

- TinyASR recibe audio mono de 16 kHz. WASAPI usa la frecuencia/configuración nativas del dispositivo; se realiza mezcla y cambio de frecuencia por intervalos racionales (incluye 44,1 y 48 kHz). No hay gramática cerrada.
- Silero evalúa bloques de 32 ms, conserva 320 ms de preroll y cierra tras 608 ms de silencio; cada segmento se decodifica con contexto completo. Una finalización streaming se prueba si la primera queda vacía. Se conservan solamente resultados finales; no se ejecutan parciales.
- Una frase continua tiene un límite de 16 s; una sesión puede seguir recibiendo más frases. Una cola PCM fija de 64 bloques (~2 s) evita el crecimiento ilimitado del audio. La entrega de texto al UI usa una sola ranura reemplazable de último resultado, sin cola de borradores ni esperas a que la interfaz confirme. Un desbordamiento/discontinuidad de PCM detiene la escucha para evitar mezclar audio perdido; no ocurre por tener un borrador sin confirmar. El micrófono está en un trabajador separado, máximo dos hilos de inferencia. Al apagarlo, se cancela y libera el motor; una decodificación en curso puede tardar en retornar, pero no publica su resultado después de cancelar.
- El límite existente de 280 MB de working set se conserva; no garantiza por sí solo private bytes ni incluye Chrome u otros procesos. CI mide ambas magnitudes en el mismo proceso GUI al reproducir voz sintética y procesar seis imágenes sintéticas de máximo tamaño. Una sesión completa con micrófono, UI, visión real y Go requiere verificación física de Windows.

### Resultados medidos (30 dic 2026)

Linux x64 virtualizado, Intel Xeon Platinum 8573C, Rust 1.101.0 release, 2 hilos ASR. Los tiempos de replay no son latencia de un micrófono Windows.

| Prueba | Resultado |
|---|---:|
| FLEURS español latinoamericano, 12 grabaciones humanas test, 291 palabras | 10 errores / 291 = **3,44 % WER** |
| Modelo cargado, replay humano + sintético | **613 ms** |
| Decodificación por segmento humano: mediana / máximo | **165 / 591 ms** |
| Pausa VAD + decodificación humana: mediana estimada | **768 ms** |
| Dos series de tres frases con pausas de 2 s | **3 segmentos de 3** en cada voz |
| Pico RSS del replay normal | **127.012.864 B** |
| Pico RSS con ASR y seis preparaciones de imagen sintética simultáneas | **148.938.752 B** |
| Pruebas Rust previas del motor de voz, último borrador, VAD, remuestreo, ambigüedad | **29/29** |

La actualización del agente incluye **39/39 pruebas Rust offline en Linux release** (incluye regresiones de voz, protocolo Go, descubrimiento, idempotencia, correlación de resultados, cancelación y bucle completo con transporte/ejecutor simulados). El replay Linux de este cambio, con ASR y seis rondas visuales sintéticas simultáneas, produjo los tres segmentos esperados y pico RSS de **151.773.184 B** (memoria privada residente al final: **91.660.288 B**). Check MSVC y compilación cruzada release Windows x64 correctos. Las métricas anteriores de voz corresponden al benchmark original; ninguna de ellas prueba una sesión física Windows con Go.

Las diez frases sintéticas iniciales (cinco por voz mexicana) obtuvieron 11 errores de 28 palabras. En la voz Claude se transcribieron «Abre Google Chrome» y «Abre Chrome» correctamente; la voz Ald confundió «Google Cron» y dejó una frase vacía. Ambas reconocieron «Confirma esta orden». Las muestras sintéticas se separan de las humanas: **no** equivalen a una prueba de tu acento colombiano. Karu no inventa una coincidencia para corregir el dictado y no abre una aplicación equivocada por un alias aproximado.

[Resultados individuales y metodología](docs/asr-benchmark.json). Corpus FLEURS es_419 test, CC BY 4.0; voces sintéticas Piper 1.4.1, modelos es_MX. El cálculo WER utiliza distancia de edición de palabras, minúsculas y puntuación eliminada, con acentos conservados. La latencia de cierre usa el último bloque marcado como voz por VAD (no anotación humana) + 608 ms de silencio + decodificación; excluye inicialización del dispositivo y reparto de mensajes. El pico RSS no es memoria privada Windows.

## Verificación y reproducción

```powershell
cargo test --release --locked
.\tools\probar-voz.ps1 -Replay
# Consulta real opcional con coste de API (no necesaria para el replay)
cargo test --release --locked go::tests::live_go -- --ignored --exact
Get-Process karu | Select-Object WorkingSet64, PeakWorkingSet64, PrivateMemorySize64
```

`--asr-replay-gui` abre la interfaz normal, sin micrófono, y alimenta los mismos VAD/decodificador con PCM sintético, simultáneamente con la preparación visual local. No usa el escritorio real ni hace solicitudes externas. El resultado JSON registra working set, memoria privada muestreada y pico de compromiso del proceso; CI rechaza valores superiores a 300.000.000 B y exige las tres frases separadas. El modo sin GUI funciona también en Linux:

```bash
python3 tools/preparar-modelos.py
cargo build --release --locked
target/release/karu --asr-replay tests/voice/replay.json target/asr.json --with-frames
python3 tools/evaluar-asr.py tests/voice/replay.json target/asr.json
```

En Windows, `Karu.exe --agent-verify-smoke` verifica el arranque de una ventana inerte de Karu mediante el mismo verificador nativo usado por `open_app`. No lanza un programa de terceros, no lee el micrófono ni contacta Go. CI la ejecuta junto con el resto de pruebas; su resultado depende del runner Windows. La prueba de regresión nativa `Karu.exe --voice-draft-smoke` abre el mismo EDIT y verifica tres dictados consecutivos, el vínculo de confirmación sin ejecutar, protección de una edición manual, borrado y descarte de un evento tardío. No activa el micrófono ni lanza aplicaciones. La prueba manual pendiente incluye dispositivo ausente, permiso, dos órdenes seguidas, negativa, silencio, palabras ambiguas, cambio de dispositivo y Esc durante decodificación; después, medir el total de la sesión con tareas visuales y proveedor real autorizado. El check cruzado de compilación no demuestra que el micrófono del usuario funcione.

## Licencias

TinyASR es la revisión Apache-2.0 [c2e03f2](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) (API 10), vendorizada sin modificaciones y con licencia original. Pesos oficiales Telegram [0b8ad96](https://huggingface.co/TelegramMessenger/TinyASR/tree/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239), Apache-2.0; el modelo de actividad vocal Silero es MIT. Véase [atribución](vendor/tinyasr/UPSTREAM.md), [licencias](docs/third-party/) y [fixture sintético](tests/voice/README.md).
