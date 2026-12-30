# Karu para Windows

Barra flotante de escritorio escrita en Rust para Windows 10/11 x64. Usa Win32, un campo EDIT Unicode y una superficie con transparencia por píxel. Sin navegador ni servidor. La voz y las acciones son demostraciones locales. Karu no graba, envía datos ni abre programas.

## Descargar

En [Karu Windows](https://github.com/owellandry/Karu/actions/workflows/windows.yml), abre una ejecución correcta de main. Descarga **Karu-Windows-x64** en Artifacts, extrae el ZIP y abre **Karu.exe**. El binario de prueba está sin firmar.

## Usar

- Ctrl + Espacio muestra u oculta la barra. Arrastra el extremo izquierdo para moverla.
- Escribe «abre Chrome», «abre notas» o «silencia el equipo». Pulsa Enter o la flecha.
- El micrófono simula «Abre Chrome». El cuadrado o Esc cancela una tarea.
- Esc en reposo oculta la barra. Si el atajo está ocupado, Esc sale. Alt + F4 cierra Karu.

## Compilar en PowerShell

Instala Rust estable con rustup y las herramientas C++ de Visual Studio con Windows SDK. Cierra la versión anterior antes de compilar.

```powershell
cargo test --locked
cargo build --release --locked
.\target\release\karu.exe
```

El ejecutable se enlaza como interfaz gráfica. La compilación local queda en target, una copia antigua en la raíz no se actualiza.

## Verificación

Las pruebas cubren comandos exactos, estados, botones y transparencia a distintas escalas. GitHub Actions comprueba el subsistema PE y el arranque. Verifica manualmente el aspecto, los cambios de monitor, el foco y los atajos en un escritorio interactivo.
