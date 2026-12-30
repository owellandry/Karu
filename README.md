# Karu · Windows x64

Barra flotante experimental en Blood 0.0.28. Usa Win32, GDI y un control EDIT del sistema. El micrófono y la ejecución de tareas son simulaciones locales. No se envía información ni se abren aplicaciones.

## Probar

En [Actions](https://github.com/owellandry/Karu/actions/workflows/windows.yml), abre una ejecución correcta, descarga **Karu-Windows-x64**, extrae el ZIP y abre **Karu.exe**. Es una compilación de prueba sin firma.

- Arrastra la barra desde KARU o el borde inferior.
- Escribe «abre Chrome», «abre notas» o «silencia el equipo» y pulsa Enter o Enviar.
- Pulsa Voz para simular «abre Chrome».
- Esc cancela una tarea. En reposo oculta la barra. Ctrl + Espacio alterna la visibilidad globalmente. Si ese atajo está ocupado, Esc en reposo sale de la aplicación.
- Alt + F4 con la barra activa termina Karu.

## Compilar

En una consola x64 de Visual Studio con LLVM, Windows SDK y Blood 0.0.28 en PATH:

```cmd
blood check
blood test --engine vm
blood build --release -o Karu.exe
editbin /SUBSYSTEM:WINDOWS Karu.exe
```

El workflow comprueba el arranque y el título de la ventana. Karu valida WS_EX_TOPMOST al mostrarla. Faltan pruebas manuales de interacción, escalado DPI y memoria sostenida.
