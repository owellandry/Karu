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
3. Revisa la frase y pulsa **Enter** o Enviar. Si el catálogo local tiene una coincidencia única, la apertura no consume tokens. También puedes decir **«confirma esta orden»** inmediatamente después de revisar una apertura local inequívoca ya visible en la barra. La confirmación corresponde solo a ese dictado y a la intervención siguiente: si otra frase llegó, la edición cambió, la sesión se canceló o la voz de confirmación comenzó antes de que el texto se mostrara (o la marca temporal del dispositivo es desconocida), no ejecuta nada. Repite la orden o pulsa Enter. La voz no tiene una confianza de transcripción calibrada; no lanza aplicaciones solo porque una frase parezca válida. Si un nombre cercano existe, Enter puede mostrar una sugerencia basada en recursos descubiertos que exige **Sí** por separado. No crea alias fonéticos ni elige entre candidatos competidores.
4. Al iniciar se buscan accesos directos del menú Inicio que apunten a ejecutables locales sin argumentos y perfiles compatibles con Chromium. Los accesos especiales, aplicaciones empaquetadas y perfiles personalizados pueden quedar fuera. Reinicia tras instalar aplicaciones. Los nombres acústicos opcionales salen del catálogo local, no de una lista fija de programas.
5. Para una tarea compleja, revisa el texto y pulsa Enviar. Si autorizas el envío, OpenCode Go recibe la petición y nombres del catálogo para DeepSeek V4.1 Flash. El audio se queda en el proceso local y no se guarda en archivos. No se ha verificado una llamada real a Go sin una clave vigente.
6. Para trabajar sobre una ventana, deja la petición en la barra, activa esa ventana y pulsa Ctrl+Alt+Espacio. El modo visual comparte una captura del área cliente y etiquetas de accesibilidad solo bajo el mecanismo de confirmación existente. Evita contenido privado. Se revisa cada acción, con un máximo de seis pasos. F8 solicita detener la tarea. Una petición en curso puede tardar en terminar.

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
| 29 pruebas Rust (incluye último borrador, VAD, remuestreo, ambigüedad, cancelación y protocolo) | **29/29** |

Las diez frases sintéticas iniciales (cinco por voz mexicana) obtuvieron 11 errores de 28 palabras. En la voz Claude se transcribieron «Abre Google Chrome» y «Abre Chrome» correctamente; la voz Ald confundió «Google Cron» y dejó una frase vacía. Ambas reconocieron «Confirma esta orden». Las muestras sintéticas se separan de las humanas: **no** equivalen a una prueba de tu acento colombiano. Karu no inventa una coincidencia para corregir el dictado y no abre una aplicación equivocada por un alias aproximado.

[Resultados individuales y metodología](docs/asr-benchmark.json). Corpus FLEURS es_419 test, CC BY 4.0; voces sintéticas Piper 1.4.1, modelos es_MX. El cálculo WER utiliza distancia de edición de palabras, minúsculas y puntuación eliminada, con acentos conservados. La latencia de cierre usa el último bloque marcado como voz por VAD (no anotación humana) + 608 ms de silencio + decodificación; excluye inicialización del dispositivo y reparto de mensajes. El pico RSS no es memoria privada Windows.

## Verificación y reproducción

```powershell
cargo test --release --locked
.\tools\probar-voz.ps1 -Replay
# Consulta real opcional con coste de API (no necesaria para el replay)
cargo test --release --locked go::live_go -- --ignored
Get-Process karu | Select-Object WorkingSet64, PeakWorkingSet64, PrivateMemorySize64
```

`--asr-replay-gui` abre la interfaz normal, sin micrófono, y alimenta los mismos VAD/decodificador con PCM sintético, simultáneamente con la preparación visual local. No usa el escritorio real ni hace solicitudes externas. El resultado JSON registra working set, memoria privada muestreada y pico de compromiso del proceso; CI rechaza valores superiores a 300.000.000 B y exige las tres frases separadas. El modo sin GUI funciona también en Linux:

```bash
python3 tools/preparar-modelos.py
cargo build --release --locked
target/release/karu --asr-replay tests/voice/replay.json target/asr.json --with-frames
python3 tools/evaluar-asr.py tests/voice/replay.json target/asr.json
```

En Windows, la prueba de regresión nativa `Karu.exe --voice-draft-smoke` abre el mismo EDIT y verifica tres dictados consecutivos, el vínculo de confirmación sin ejecutar, protección de una edición manual, borrado y descarte de un evento tardío. No activa el micrófono ni lanza aplicaciones. La prueba manual pendiente incluye dispositivo ausente, permiso, dos órdenes seguidas, negativa, silencio, palabras ambiguas, cambio de dispositivo y Esc durante decodificación; después, medir el total de la sesión con tareas visuales y proveedor real autorizado. El check cruzado de compilación no demuestra que el micrófono del usuario funcione.

## Licencias

TinyASR es la revisión Apache-2.0 [c2e03f2](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) (API 10), vendorizada sin modificaciones y con licencia original. Pesos oficiales Telegram [0b8ad96](https://huggingface.co/TelegramMessenger/TinyASR/tree/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239), Apache-2.0; el modelo de actividad vocal Silero es MIT. Véase [atribución](vendor/tinyasr/UPSTREAM.md), [licencias](docs/third-party/) y [fixture sintético](tests/voice/README.md).
