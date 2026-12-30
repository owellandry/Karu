# Karu v1

Maqueta interactiva de un asistente de escritorio en español. Descarga el repositorio con **Code → Download ZIP**, descomprime y abre **index.html** en Edge o Chrome. Funciona sin conexión y sin claves.

- Escribe «abre Chrome», «abre notas» o «silencia el equipo». También puedes pulsar las sugerencias.
- El micrófono simula «abre Chrome». Esc cancela la escucha o la ejecución. En reposo, Esc oculta la barra y Ctrl + Espacio la muestra dentro de la página.
- La luna cambia el tema. El paisaje se dibuja localmente.

## Alcance

Blood controla las transiciones y el reconocimiento determinista de frases. La vista HTML, CSS y JavaScript usa el módulo WebAssembly integrado en core.js. Las acciones son simuladas. No captura audio, no controla Windows, no llama a DeepSeek y no mide la latencia del futuro motor de voz.

## Recompilar

Blood 0.0.28, Clang con soporte wasm32, wasm-ld y Node.js 22 o posterior. Ejecuta desde la raíz:

```sh
blood check
blood lint
blood test --engine vm
node build.mjs
node test.mjs
```

El build actualiza core.js y genera Karu-v1.html, una copia autónoma para distribuir. Para modificar las reglas edita karu.blood y recompila.
