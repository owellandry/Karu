# Karu para Windows x64

Barra flotante nativa en Rust. Usa el reconocimiento de escritorio SAPI en español y el micrófono predeterminado. Empieza a escuchar al abrirse. El dictado se procesa localmente.

## Inicio en PowerShell

Instala Rust estable con las herramientas de C++ de Visual Studio para compilar. Si ya tienes el ejecutable, usa .\Karu.exe en lugar de cargo run.

```powershell
git pull --ff-only origin main
$env:OPENCODE_GO_API_KEY = [Net.NetworkCredential]::new('', (Read-Host 'Clave de OpenCode Go' -AsSecureString)).Password
cargo run --release --locked
```

La clave dura en esta sesión de PowerShell. Es opcional para la voz y las aperturas locales.

## Uso

- Di «abre Chrome», «ve al perfil de Owellandry» o «abre Chrome con el perfil de Owellandry». Usa los nombres de tu equipo. Las coincidencias únicas se ejecutan directamente, incluso con la barra oculta. El sonido de fondo puede activar órdenes.
- Al iniciar se buscan accesos directos del menú Inicio que apunten a ejecutables locales sin argumentos y perfiles compatibles con Chromium. Los accesos especiales, aplicaciones empaquetadas y perfiles personalizados pueden quedar fuera. Reinicia tras instalar aplicaciones.
- El resto del dictado queda en la barra. Revisa el texto y pulsa Enter o la flecha para solicitar una tarea. Si autorizas el envío, OpenCode Go recibe la petición y nombres del catálogo para DeepSeek V4.1 Flash. El audio se queda en Windows.
- Para trabajar sobre una ventana, deja la petición en la barra, activa la ventana deseada y pulsa Ctrl+Alt+Espacio. El modo visual comparte también una captura del área cliente y etiquetas de accesibilidad. Evita contenido privado. Revisa cada acción. Puede activar controles, rellenar campos, desplazarse y hacer clic, con un máximo de seis pasos. Depende del soporte de imágenes del modelo y de la accesibilidad de la aplicación.
- Ctrl+Espacio muestra u oculta la barra. Ctrl+Mayús+Espacio cambia el estado del micro. F8 solicita detener la tarea. Una petición en curso puede tardar en terminar.

## Verificación

```powershell
cargo test --release --locked
cargo test --release --locked frame::tests::repeated_frames -- --nocapture
# Consulta real opcional con coste de API
cargo test --release --locked go::live_go -- --ignored
Get-Process karu | Select-Object WorkingSet64, PeakWorkingSet64, PrivateMemorySize64
```

La prueba sintética comprueba en Windows un pico inferior a 300 000 000 bytes durante la preparación de imágenes. Mide también el proceso real después de varias órdenes y tareas visuales. El límite solicitado de 280 MB de memoria residente no garantiza el consumo total de memoria privada ni incluye servicios externos.
