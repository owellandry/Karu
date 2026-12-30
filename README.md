# Karu para Windows

Barra flotante en Rust y Win32 para Windows x64. El reconocimiento usa Microsoft SAPI en el equipo. Karu no guarda grabaciones ni requiere claves, DeepSeek o un servicio web.

## Abrir Chrome

1. Instala Google Chrome en una ubicación estándar. En Configuración de Windows, permite el micrófono para aplicaciones de escritorio y selecciona la entrada predeterminada.
2. Usa un reconocedor SAPI de español de 64 bits. Si falta, revisa **Hora e idioma → Idioma y región → Opciones de idioma → Reconocimiento de voz** para español de España o México. Las voces de lectura y los paquetes de dictado pueden no incluir un reconocedor SAPI.
3. Abre Karu y pulsa el micrófono o **Ctrl + Mayús + Espacio**. Cuando aparezca «Escuchando», di «abre Chrome» o «abre Google Chrome». También puedes escribirlo y pulsar Enter.
4. Esc o el cuadrado cancela la escucha. Ctrl + Espacio muestra u oculta la barra. Arrastra el extremo izquierdo para moverla. Alt + F4 sale de Karu.

Cada activación escucha una orden durante un máximo previsto de siete segundos tras inicializar el motor. No hay escucha permanente. Si otro programa ocupa un atajo, usa el botón. El reconocimiento restringido puede equivocarse con ruido o frases similares. Karu solo inicia chrome.exe desde Program Files o LocalAppData, sin argumentos. El aviso confirma la solicitud de inicio, no que Chrome haya terminado de cargar.

## Descargar o compilar

En [Actions](https://github.com/owellandry/Karu/actions/workflows/windows.yml) descarga **Karu-Windows-x64** de una ejecución correcta de main. Extrae y abre Karu.exe. El ejecutable de prueba está sin firmar.

Con Rust estable, MSVC y Windows SDK, cierra la versión anterior y ejecuta en PowerShell

```powershell
cargo test --locked
cargo build --release --locked
.\target\release\karu.exe
```

## Memoria y prueba manual

Karu solicita a Windows un máximo de 280 000 000 bytes de memoria residente del proceso, incluido SAPI. Si Windows rechaza el límite, la voz queda deshabilitada. No es un límite de memoria virtual ni incluye Chrome o servicios del sistema. CI comprueba el pico al arrancar. Para comprobar la sesión completa, inicia Karu, prueba varias órdenes, una cancelación y el silencio, y antes de salir ejecuta

```powershell
Get-Process Karu | Select-Object Id, WorkingSet64, PeakWorkingSet64,
  @{Name='DentroDe300MB';Expression={$_.PeakWorkingSet64 -le 300000000}}
```

Confirma que el micrófono se libera, que cancelar no inicia Chrome y que un intento sin Chrome instalado informa del error.
