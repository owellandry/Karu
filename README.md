# Karu para Windows

Barra flotante en Rust y Win32 para Windows x64. El reconocimiento usa Microsoft SAPI en el equipo. Karu no guarda grabaciones ni requiere claves, DeepSeek o un servicio web.

## Abrir Chrome

1. Instala Google Chrome en una ubicación estándar. En Configuración de Windows, permite el micrófono para aplicaciones de escritorio y selecciona la entrada predeterminada.
2. Usa un reconocedor SAPI de español de 64 bits. Si falta, revisa **Hora e idioma → Idioma y región → Opciones de idioma → Reconocimiento de voz** para español de España o México. Las voces de lectura y los paquetes de dictado pueden no incluir un reconocedor SAPI.
3. Karu inicia el micrófono al abrirse. El icono verde muestra la escucha activa. Puedes escribir al mismo tiempo. No hay palabra de activación y el sonido ambiente puede activar órdenes por error.
4. Pulsa el micrófono o Ctrl + Mayús + Espacio para alternar la escucha. Esc la apaga. Ctrl + Espacio oculta la interfaz **y mantiene la escucha**. Alt + F4 cierra Karu.

## Órdenes locales por voz o texto

- «Abre Chrome» y después «ve al perfil de Owellandry», o «abre Chrome con el perfil de Owellandry».
- «Abre YouTube», «abre Gmail» y «ve a GitHub» usan el último perfil solicitado durante esta ejecución. Una ventana abierta previamente puede seguir visible.
- «Abre notas» y «abre la calculadora».
- «Deja de escuchar» apaga el micrófono y descarta las órdenes pendientes.

Karu lee los nombres de perfiles de Google Chrome estable desde Local State en la carpeta de datos local. Acepta el nombre del perfil, nombre de cuenta o parte anterior a @ del correo. Si varios perfiles coinciden, usa un nombre único. Para actualizar el vocabulario tras renombrar un perfil, apaga y vuelve a activar el micrófono. El perfil debe existir en Default o Profile N. Karu no crea perfiles ni inicia sesión. Solo se pasan a Chrome directorios validados y destinos predefinidos.

La escucha procesa una orden tras otra hasta que la desactives, cierres la app o falle el dispositivo. El motor usa una gramática limitada y puede confundir frases parecidas. La confirmación indica que Windows aceptó iniciar el proceso. No comprueba la ventana resultante.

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
