# Karu para Windows x64

Barra flotante nativa en Rust. Voz libre **local** con TinyASR de Telegram, modelo INT4 multilingüe en español, Silero VAD y captura WASAPI. El reconocimiento no usa SAPI ni el paquete de reconocimiento de Windows; la síntesis hablada opcional sí usa una voz SAPI instalada. Descubre aplicaciones/perfiles disponibles y resuelve aperturas localmente; mantiene DeepSeek V4.1 Flash por OpenCode Go para tareas complejas. Incluye continuidad de sesión, memoria SQLite opt-in, recordatorios locales y permisos acotados.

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

1. Pulsa Voz o **Ctrl+Mayús+Espacio**. La primera vez Karu ofrece **voz de órdenes (autoenvío)** durante esta sesión: si aceptas, cada frase final de TinyASR se envía inmediatamente, sin Enter, mientras el micrófono esté activo y la barra visible. Las aperturas simples se resuelven localmente; con Go configurado, las complejas envían **texto**, nunca audio. El alcance básico de Go sigue siendo una autorización independiente y revocable, resuelta una vez al activar este modo. Si eliges No, Voz funciona como **dictado manual**. Puedes cambiar el modo en Ajustes (F2); al abrir Ajustes se cierra la generación de captura, conservando el borrador visible, y debes volver a activar Voz. Karu no escucha al abrirse; ocultar la barra, apagar Voz o decir «apaga el micrófono» cancela la captura y los finales pendientes.
2. Di una frase libre, por ejemplo «abre Google Chrome». Cuando VAD cierra la frase y termina la decodificación, aparece el **final** (no los parciales), y en modo órdenes se envía una sola vez si no hay otra tarea en curso y sigue siendo el último final válido. Si Karu está ocupado conserva únicamente el último borrador vocal, visible con Enter para enviarlo manualmente: **jamás lo autoejecuta al terminar la tarea anterior**. Una frase que ya había empezado durante esa tarea y se decodifica más tarde también queda retenida. Una nueva frase después del fin puede iniciar otra tarea; no hay cola creciente ni reintentos automáticos. Si escribes/pegas/editas a mano, ese texto queda protegido hasta borrarlo o enviarlo. Una sugerencia aproximada local, destino ambiguo o apertura local sensible queda para revisión: Enter o confirmación explícita.
3. En dictado manual, revisa y pulsa **Enter** o Enviar; también se puede decir «confirma esta orden» inmediatamente después de revisar el borrador visible, vinculado a la intervención siguiente. Si llegó otra frase, cambió la edición/sesión o la confirmación empezó antes de mostrarse el texto, no se ejecuta. **Ctrl+Enter** fuerza el modo local y **Mayús+Enter** fuerza Go. «Cancelar», «cancela la tarea», «detente» y los controles explícitos de micrófono se manejan localmente; no se envían como peticiones. F8 cancela la tarea y descarta los finales/borradores vocales pendientes. No hay confianza ASR calibrada: activa voz de órdenes solo cuando quieras enviar lo que se oye.
4. El modo local no inventa aliases ni elige entre candidatos competidores; una sugerencia aproximada requiere revisión. Un fallo de Go no desencadena automáticamente una apertura local. Al iniciar se descubren recursos del menú Inicio y del registro Windows App Paths (usuario/equipo, 32/64 bits), además de perfiles compatibles con Chromium. Los accesos con argumentos, aplicaciones empaquetadas y perfiles especiales pueden quedar fuera; reinicia tras instalar apps.
5. En el primer envío a Go de una sesión se ofrece **un alcance básico revocable**: nombres de apps y ventanas, no rutas, títulos, perfiles personales ni capturas, y acciones normales en el objetivo enviado. Si lo aceptas, no se pide permiso otra vez para cada búsqueda de app ni apertura normal inequívoca. Si lo rechazas, sigue habilitado conversar con Go usando el texto enviado, pero no compartir catálogo ni actuar a través de esos IDs. Ajustes permite revocarlo/activarlo; se vuelve a pedir al reiniciar Karu. El modelo pide una herramienta, Karu valida alcance y argumentos, ejecuta localmente cuando corresponde, devuelve evidencia y publica el resultado en la tarjeta. Pulsa el encabezado para avanzar página, Cerrar para plegarlo y el estado para reabrir.
6. Para trabajar sobre una ventana, deja el texto revisado en la barra, activa la ventana y pulsa **Ctrl+Alt+Espacio**. El modo visual no comparte memoria/turnos previos ni imágenes por iniciativa propia. Karu pide permiso específico para capturas y etiquetas de **esa ventana/título durante esa tarea**; al cambiar la ventana o título, pide otro permiso. Los campos de contraseña visibles detectados bloquean esa inspección. La navegación inequívoca y el desplazamiento dentro del objetivo autorizado no piden permisos repetidos; los puntos de clic, ediciones, controles ambiguos, perfiles, cambios sensibles o destinos no identificados sí requieren revisión. No hay captura del escritorio completo ni control libre de terminales o UAC. No incluyas secretos. **F8** detiene; una operación síncrona puede tardar y una acción ya enviada no puede deshacerse automáticamente.
7. Pulsa **Ajustes** (o clic derecho sobre la barra, o F2 cuando tiene foco). Allí se habilita o revoca continuidad de conversación, voz de respuesta, memoria/recordatorios, alcance de Go, se consultan turnos y registro, se guardan hechos y se borran datos. Las opciones de conversación, voz de respuesta y alcance básico duran solo la sesión. La memoria SQLite habilitada persiste al reiniciar.

## Conversación, memoria y recordatorios

**Continuidad sin enviar todo:** Karu mantiene hasta seis intercambios recientes normales, acotados, en RAM. Activar «continuidad con Go» permite incluir hasta cuatro turnos anteriores relevantes a la sesión al enviar una nueva petición Go; se excluyen turnos visuales, capturas, resultados brutos y formas comunes de secretos. «Nueva conversación» limpia la sesión RAM. El contexto se serializa como datos, no órdenes; la petición nueva es la única autoridad para actuar. En voz de órdenes explícitamente autorizada se envían los finales automáticamente; en dictado manual se confirma cada turno. Nunca se envía audio ni se envían parciales.

**Memoria duradera:** SQLite bundled (`rusqlite 0.39.0`), esquema versionado, en `%LOCALAPPDATA%\Karu\memory.sqlite3`. Apagada por defecto: abrir Karu puede inicializar el esquema y configuración, sin retener contenido. Al activar memoria, se conservan intercambios normales completados aptos para memoria, y preferencias/proyectos/decisiones que guardes explícitamente:

- Escribe o dicta el dato sin enviarlo, abre Ajustes y selecciona «Guardar el texto del campo como preferencia/proyecto/decisión». Se muestra lo que se guardará y debes confirmarlo.
- «Ver memoria guardada» muestra hechos y turnos recientes con ID `f…` y `t…`. Escribe el ID en el campo y elige «Borrar recuerdo». «Borrar memoria guardada» limpia turnos/hechos; «Borrar memoria, tareas y registro; apagar» elimina todos los datos de Karu y deshabilita la memoria.
- Antes de Go se buscan coincidencias locales por palabras, con relevancia/recencia, máximo cinco elementos y 4 KiB; se presentan los fragmentos exactos en un único aviso de autorización por tarea. Si eliges No, Go no recibe esos recuerdos. Para evitar avisos por frase, el autoenvío vocal no recupera recuerdos de disco automáticamente: comparte solo el texto actual y continuidad RAM que ya hayas activado. El envío manual permite aprobar recuerdos relacionados. La continuidad de sesión es una autorización aparte. El contexto total de sesión/memoria se limita a 12 KiB. No embeddings ni recuperación remota, y ningún dato de memoria se recupera/guarda automáticamente en modo visual.
- Retención máxima: 120 turnos, 128 hechos explícitos, 240 entradas de registro. Los hechos no se sobrescriben al inferir una preferencia; son explícitos. Registro de categoría de acción/resultado/fecha únicamente, sin texto, rutas, títulos, claves o imágenes. «Apagar memoria» pausa escritura/recuperación/recordatorios conservando datos para revisión/borrado local.
- La base es local **sin cifrado**; no se garantizan secretos desconocidos ni borrado forense de backups/disco. El filtro de credenciales comunes y exclusión visual son protecciones, no detector infalible de privacidad. No guardes contraseñas.

**Recordatorios locales:** activa memoria, escribe `revisar Karu | 10` y elige «Programar recordatorio: campo texto | minutos». Se revisa el título y tiempo antes de persistir. El mismo proceso comprueba vencimientos y muestra la tarjeta (también si la barra está oculta); no se ejecuta una acción de terceros ni se contacta al modelo, y no se instala un servicio. Con Karu cerrado, el aviso espera al siguiente inicio. El resultado significa mostrado en UI, no leído. «Ver recordatorios» muestra estados e IDs `r…`; para cancelar/eliminar escribe `rID` y usa el ajuste correspondiente. Cola persistente con reclamación transaccional, lease de cinco minutos y recuperación después de interrupción; puede volver a mostrarse tras un fallo entre mostrar y confirmar. Límite de 128 pendientes y 128 históricos.

**Respuesta hablada:** en Ajustes activa «respuesta hablada local». Se utiliza SAPI solo como **TTS**, con una voz Microsoft clásica instalada (prioridad es-CO, es-MX, es-ES; si no, otra voz Microsoft disponible), texto plano, sin SSML/archivos, sin servicio remoto de voz ni SAPI reconocimiento. La respuesta hablada es opt-in, no se lee contenido de tareas visuales y no reproduce secretos detectados. Para evitar que Karu se escuche a sí mismo, cierra la sesión WASAPI/ASR y espera el cierre completo antes de hablar; después de acabar, espera 350 ms y reactiva Voz si estaba habilitada y la barra es visible. **F8/Esc interrumpen**; el botón Voz cambia si se reanudará. No hay interrupción por voz durante playback ni cancelación acústica real todavía. Si no se puede confirmar que terminó el audio, no se reactiva automáticamente el micrófono. Hay coste de recarga de TinyASR después de hablar; mide el efecto en tu equipo.

Referencias de implementación TTS: [SAPI SPEAKFLAGS](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ms717252(v=vs.85)), [SpeakCompleteEvent](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ms719825(v=vs.85)), [EnumTokens](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ms718145(v=vs.85)).

## Agente nativo: modelo, herramientas y verificación

Karu usa el endpoint oficial de [OpenCode Go](https://opencode.ai/docs/console/go/) mediante WinHTTP, con herramientas tipadas de Chat Completions. El modelo inicial es `deepseek-v4.1-flash-fast`; puede seleccionarse explícitamente `deepseek-v4.1-flash` por sesión si tu cuenta lo admite:

```powershell
$env:KARU_GO_MODEL = 'deepseek-v4.1-flash'
cargo run --release --locked
```

No hay cambio automático de modelo, reintentos silenciosos ni llamada de búsqueda externa. Un 403 indica que se debe revisar la suscripción, acceso al modelo o [restricción de región del workspace](https://opencode.ai/docs/console/go/#enable-restricted-models); Karu no modifica esos ajustes. No se han hecho peticiones reales a Go en las pruebas de integración de este cambio.

| Herramienta | Contrato y verificación |
|---|---|
| `list_apps(query)` | Con alcance básico de sesión: nombres y alias encontrados localmente e IDs opacos estables durante la tarea; sin rutas. Perfiles personales excluidos por defecto y solo compartidos con permiso específico si la petición y consulta los mencionan. |
| `open_app(app_id)` | Solo IDs descubiertos/revelados por esta tarea. Una apertura normal nombrada inequívocamente en el objetivo y dentro del alcance no requiere segundo permiso; opción ambigua, perfil o ejecutable potencialmente sensible requiere revisión. Comparación de ejecutable, PID/identidad y ventanas visibles antes/después; no afirma éxito visual por aceptar un spawn. |
| `list_windows` | Con alcance básico: nombres de aplicaciones de ventanas visibles, IDs temporales ligados al HWND, PID y tiempo de creación del proceso. No se envían títulos. |
| `focus_window(window_id)` | Sin permiso repetido si corresponde al objetivo nombrado/seleccionado/aplicación abierta; si es otra ventana, confirma con título local. Comprueba realmente el destino con GetForegroundWindow. |
| `inspect_ui(window_id)` | Solo en modo visual con permiso por ventana y título durante la tarea; bloquea contraseña visible detectada. Etiquetas UI Automation acotadas y JPEG área cliente redimensionado. Sin fallback al escritorio. |
| `click`, `fill`, `click_point`, `scroll` | Solo modo visual, destino/control de una inspección reciente. Scroll y controles de navegación claramente identificados dentro del alcance sin repetir permiso; clic coordenado, edición y controles de efecto no claro requieren Sí; credenciales conocidas se bloquean. Se distinguen acciones aceptadas por Windows de efectos comprobados; requiere nueva inspección para determinar el resultado. |

Cada tarea tiene un ID/sesión, hasta seis herramientas y una respuesta final, una llamada por ronda, validación estricta de JSON y correlación del ID de resultado de herramienta. Límite de 2 MiB por petición, 256 KiB de respuesta HTTP, una captura actual de hasta 1,5 MiB y resultados locales acotados. Se detienen acciones idénticas repetidas sin progreso y no se ejecuta código, comandos, argumentos arbitrarios ni rutas inventadas por el modelo. Presupuesto temporal de 180 s entre operaciones; WinHTTP tiene timeouts, y F8 se comprueba antes/después de operaciones síncronas y permisos. Una espera de confirmación o UI Automation no garantiza cancelación inmediata. Los títulos/las etiquetas y contexto recibido se tratan como datos, no instrucciones. La clasificación de navegación es conservadora: no se concede permiso general para enviar mensajes, comprar, borrar, iniciar sesión ni ejecutar comandos. Se revisa el efecto desconocido o sensible. No se afirma que la política interna de Sky sea idéntica.

La evidencia de una apertura puede ser ventana nueva observada, ventana activada observada, ya visible (sin nueva ventana), proceso existente sin ventana, inicio no confirmado o fallo; un perfil de navegador específico no se considera verificado solo por observar una ventana del ejecutable. El modelo no puede atribuir éxito local sin una evidencia independiente en la tarjeta.

## Motor de voz y memoria

- TinyASR recibe audio mono de 16 kHz. WASAPI usa la frecuencia/configuración nativas del dispositivo; se realiza mezcla y cambio de frecuencia por intervalos racionales (incluye 44,1 y 48 kHz). No hay gramática cerrada.
- Silero evalúa bloques de 32 ms, conserva 320 ms de preroll y cierra tras 608 ms de silencio; cada segmento se decodifica con contexto completo. Una finalización streaming se prueba si la primera queda vacía. Se conservan solamente resultados finales; no se ejecutan parciales.
- Una frase continua tiene un límite de 16 s; una sesión puede seguir recibiendo más frases. Una cola PCM fija de 64 bloques (~2 s) evita el crecimiento ilimitado del audio. La entrega de texto al UI usa una sola ranura reemplazable de último resultado, sin cola de borradores ni esperas a que la interfaz confirme. Un desbordamiento/discontinuidad de PCM detiene la escucha para evitar mezclar audio perdido; no ocurre por tener un borrador sin confirmar. El micrófono está en un trabajador separado, máximo dos hilos de inferencia. Al apagarlo, se cancela y libera el motor; una decodificación en curso puede tardar en retornar, pero no publica su resultado después de cancelar.
- El límite existente de 280 MB de working set se conserva; no garantiza por sí solo private bytes ni incluye Chrome u otros procesos. CI mide ambas magnitudes en el mismo proceso GUI al reproducir voz sintética, procesar seis imágenes sintéticas de máximo tamaño y poblar/consultar SQLite en RAM (sin base del usuario). Una sesión completa con micrófono, UI, visión real y Go requiere verificación física de Windows.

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

La actualización anterior del agente incluía **39/39 pruebas Rust offline en Linux release** (incluye regresiones de voz, protocolo Go, descubrimiento, idempotencia, correlación de resultados, cancelación y bucle completo con transporte/ejecutor simulados). El replay Linux de ese cambio, con ASR y seis rondas visuales sintéticas simultáneas, produjo los tres segmentos esperados y pico RSS de **151.773.184 B** (memoria privada residente al final: **91.660.288 B**). Check MSVC y compilación cruzada release Windows x64 correctos. Las métricas anteriores de voz corresponden al benchmark original; ninguna de ellas prueba una sesión física Windows con Go.

Fase conversación + memoria: **55/55 pruebas release offline en Linux**, incluidas nueve pruebas SQLite reales, enrutamiento local, contexto explícito, alcance conservador y exclusión mutua TTS/micrófono. El nuevo replay ASR + seis rondas gráficas sintéticas + SQLite en memoria produjo **3/3 frases** y pico RSS de **152.567.808 B**; memoria privada residente al final **95.518.720 B**. Check cruzado Windows x64 con tests correcto; no mide TTS real, latencia del micrófono ni private bytes Windows. CI aplica el umbral de 300 MB a su replay nativo; la sesión física con TTS/Go y acento colombiano requiere prueba en el PC.

Autoenvío de voz: **60/60 pruebas release offline en Linux**, incluidas cinco nuevas regresiones de final actual/duplicados, autorización, BUSY y decodificación tardía, controles locales y cancelación. El check Windows x64 con tests pasó; el smoke Win32 con transporte simulado se ejecuta en CI, no en Linux. No se usó una clave Go real.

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

`--asr-replay-gui` abre la interfaz normal, sin micrófono, y alimenta los mismos VAD/decodificador con PCM sintético, simultáneamente con la preparación visual local y SQLite sintética en memoria. No abre la base del usuario. No usa el escritorio real ni hace solicitudes externas. El resultado JSON registra working set, memoria privada muestreada y pico de compromiso del proceso; CI rechaza valores superiores a 300.000.000 B y exige las tres frases separadas. El modo sin GUI funciona también en Linux:

```bash
python3 tools/preparar-modelos.py
cargo build --release --locked
target/release/karu --asr-replay tests/voice/replay.json target/asr.json --with-frames
python3 tools/evaluar-asr.py tests/voice/replay.json target/asr.json
```

En Windows, `Karu.exe --agent-verify-smoke` verifica el arranque de una ventana inerte de Karu mediante el mismo verificador nativo usado por `open_app`. No lanza un programa de terceros, no lee el micrófono ni contacta Go. CI la ejecuta junto con el resto de pruebas; su resultado depende del runner Windows. La prueba de regresión nativa `Karu.exe --voice-draft-smoke` abre el mismo EDIT y verifica tres dictados consecutivos, el vínculo de confirmación sin ejecutar, protección de una edición manual, borrado y descarte de un evento tardío. No activa el micrófono ni lanza aplicaciones. `Karu.exe --voice-auto-smoke` usa el mismo EDIT, buzón y entrada de envío con transporte simulado: ningún parcial, dos finales consecutivos, duplicado descartado, BUSY y final tardío retenidos, edición manual, cancelación/mute, dictado manual y fallo sin reintentos. No activa micrófono, red ni aplicaciones. La prueba manual pendiente incluye dispositivo ausente, permiso, dos órdenes seguidas, negativa, silencio, palabras ambiguas, cambio de dispositivo y Esc durante decodificación; después, medir el total de la sesión con tareas visuales y proveedor real autorizado. El check cruzado de compilación no demuestra que el micrófono del usuario funcione.

## Siguientes fases (no implementadas todavía)

1. Medir en Windows real p50/p95 de inicio VAD → dictado → envío/acción verificada → respuesta, latencia de cierre y reanudación TTS, pico working set/private bytes; corpus de acento colombiano con muestras voluntarias y sin enviar audio al proveedor. Límite objetivo total ≤300 MB.
2. Interrupción por voz real sin bucles: cancelación acústica/echo reference y detección validada, mantener TinyASR en pausa sin recargar si las mediciones justifican memoria y latencia. Evaluar una voz local española más natural sin sobrepasar el presupuesto.
3. Catálogo modular de capacidades para browser y archivos con alcance explícito por recurso, lectura mínima, validación de origen y revalidación OS; las escrituras/borrados/envíos/compras/credenciales o escalada requieren autorización concreta. No shell arbitrario ni control automático de UAC. La versión actual solo tiene herramientas apps/ventanas/UIA y recordatorios explícitos.
4. Motor de tareas de fondo: ejecución persistente de capacidades autorizadas, prioridad, cancelación y recuperación, notificación solo relevante. La cola actual **solo** muestra recordatorios locales explícitos mientras Karu está abierto; no agenda tareas remotas ni hace cambios externos al vencer.
5. Mejorar exploración/búsqueda y exportación selectiva de memoria, expiración por categoría y protección OS/cifrado local. No enviar historial completo. Las coincidencias actuales son léxicas, no semánticas.

## Licencias

TinyASR es la revisión Apache-2.0 [c2e03f2](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) (API 10), vendorizada sin modificaciones y con licencia original. Pesos oficiales Telegram [0b8ad96](https://huggingface.co/TelegramMessenger/TinyASR/tree/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239), Apache-2.0; el modelo de actividad vocal Silero es MIT. SQLite bundled es de dominio público ([SQLite copyright](https://sqlite.org/copyright.html)); rusqlite y libsqlite3-sys son MIT ([licencia](docs/third-party/rusqlite-and-libsqlite3-sys-LICENSE.txt)). Véase [atribución](vendor/tinyasr/UPSTREAM.md), [licencias](docs/third-party/) y [fixture sintético](tests/voice/README.md).
