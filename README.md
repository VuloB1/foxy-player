# Foxy Player

![Foxy Player](assets/foxy.png)

Reproductor de video en Rust inspirado en MPC-HC.
GPUI para la interfaz, libmpv para reproducir (Direct3D 11 + decodificación por hardware).

## Preparación (Windows 11, una sola vez)

1. Instala Rust estable actualizado (`rustup update stable`) y las
   *Visual Studio Build Tools* con "Desarrollo de escritorio con C++".
2. Descarga libmpv: en https://github.com/shinchiro/mpv-winbuild-cmake/releases
   baja `mpv-dev-x86_64-v3-<fecha>.7z` (la variante v3 aprovecha AVX2 de tu Ryzen).
3. Extrae `libmpv-2.dll` dentro de la carpeta `libmpv/` del proyecto.
4. Abre **Developer PowerShell for VS**, entra al proyecto y ejecuta:
   `powershell -ExecutionPolicy Bypass -File scripts\generar-mpv-lib.ps1`

## Ejecutar

    cargo run --release -- "C:\ruta\a\video.mkv"

`build.rs` copia `libmpv-2.dll` junto al ejecutable automáticamente.

## Crear el instalador

1. Instala Inno Setup 6 (una sola vez): `winget install JRSoftware.InnoSetup`
2. Desde la raíz del proyecto:
   `powershell -ExecutionPolicy Bypass -File scripts\crear-instalador.ps1`
3. El instalador queda en `dist\FoxyPlayer-Setup-<versión>.exe`.

El instalador incluye `foxy-player.exe` y `libmpv-2.dll`, crea el acceso en el
menú Inicio (y en el escritorio si se marca), agrega Foxy Player a "Abrir con"
para los formatos de video y audio, y trae desinstalador. No requiere instalar
nada más: el runtime de C va dentro del `.exe` (ver `.cargo/config.toml`).
Funciona en Windows 10 y 11 de 64 bits.

## Funciones

- Interfaz al estilo MPC-HC: menú, barra de búsqueda con marcas de capítulos y
  tiempo al pasar el mouse, barra de herramientas, barra de estado.
- Lista de reproducción con los videos de la carpeta (Ctrl+P).
- Mini reproductor flotante en la esquina (Ctrl+M; doble clic o Esc para volver).
- Pantalla completa con controles que aparecen al llevar el mouse abajo.
- Teclas multimedia del teclado y panel multimedia de Windows con el título.
- Botones anterior / reproducir / siguiente en la vista previa de la barra de
  tareas, y progreso del video en el ícono.
- Idioma de audio y subtítulos preferidos, retraso y tamaño de subtítulos.
- Movimiento fluido (interpolación), Anime4K, normalizar volumen.
- Nitidez estilo FSR (RCAS, de AMD FidelityFX): barra deslizante en Preferencias, niveles rápidos
  en Imagen > Nitidez y atajo Ctrl+Alt+↑ / ↓. Se aplica sobre la imagen ya escalada.
- Brillo, contraste, saturación, zoom, rotación, relación de aspecto y
  rellenar pantalla.
- Enlaces de YouTube, Twitch y otros sitios: copia el enlace y presiona Ctrl+V.
  La primera vez, Foxy Player descarga solo yt-dlp y Deno (unos 60 MB) en
  `%LOCALAPPDATA%\Foxy Player\tools`. Ayuda > "Actualizar yt-dlp" lo mantiene al
  día. Si un enlace no abre, el detalle queda en `%APPDATA%\Foxy Player\mpv.log`.
- Directos (Twitch, YouTube en vivo): botón "Ir al directo" que salta al borde de la
  transmisión sin reconectar (tecla G); aparece solo en directos y muestra cuánto
  retraso acumulaste. "Recargar transmisión" está en el menú Reproducir.
- Miniatura del video al pasar el mouse por la barra de búsqueda (se puede
  desactivar o elegir tamaño pequeño, mediano o grande en Preferencias o en Ver).
- Ventana de Preferencias (Ctrl+,).
- Recuerda el tamaño, la posición y si estaba maximizada; si la posición guardada
  queda fuera de las pantallas (monitor desconectado, otra resolución), la
  ventana se recoloca sola dentro de la pantalla visible.
- Una sola instancia; recuerda posición, volumen, recientes y preferencias.

## Atajos

| Acción | Atajo |
|---|---|
| Reproducir / pausa | Espacio, clic en el video |
| Detener | `.` |
| Pantalla completa | Doble clic, Alt+Enter, F11 (Esc para salir) |
| Mini reproductor | Ctrl+M |
| Lista de reproducción | Ctrl+P |
| Adelantar / retroceder | → / ← (5 s), Shift + flechas (30 s), Ctrl + rueda |
| Fotograma siguiente / anterior | Ctrl + → / Ctrl + ← |
| Capítulo anterior / siguiente | Ctrl+RePág / Ctrl+AvPág |
| Archivo anterior / siguiente | RePág / AvPág |
| Velocidad | Ctrl + ↑ / Ctrl + ↓, Ctrl+R normal |
| Volumen | ↑ / ↓, rueda sobre el video (5 % por clic) |
| Amplificar hasta 200 % | Rueda: se frena en 100 %, vuelve a girarla (15 % por clic) |
| Silenciar | M |
| Retraso de subtítulos | F1 / F2 (Shift+F1 / Shift+F2 para el audio) |
| Tamaño de subtítulos | Alt + ↑ / Alt + ↓ |
| Bucle A-B | L |
| Guardar captura | Alt+I (Imágenes\Foxy Player) |
| Abrir enlace copiado | Ctrl+V |
| Nitidez (FSR) | Ctrl+Alt + ↑ / ↓ |
| Siempre visible | Ctrl+T |
| Preferencias | Ctrl+, |
| Abrir | Ctrl+O o arrastrar y soltar (los subtítulos se agregan al video) |

## Si abre o cierra lento

Para medir dónde se va el tiempo, ejecuta desde PowerShell:

    $env:FOXY_TRACE = 1; & "C:\Program Files\Foxy Player\foxy-player.exe"

Los tiempos quedan en `%APPDATA%\Foxy Player\trace.log`.

## Estructura

- `assets/` – logo (SVG, PNG) e ícono `.ico` que se incrusta en el `.exe`.

- `src/main.rs` – arranque de GPUI y creación de la ventana.
- `src/video_host.rs` – ventana hija Win32 donde mpv dibuja el video.
- `src/player.rs` – opciones de mpv, comandos y avisos OSD.
- `src/ui.rs` – ventana principal: menú, video, atajos y barra de estado.
- `src/controls.rs` – barra de búsqueda y de herramientas (compartida).
- `src/overlay.rs` – controles flotantes de pantalla completa.
- `src/config.rs` – configuración guardada.
- `src/win.rs` – utilidades de Windows (cursor, siempre visible, mini reproductor, una sola instancia).
- `src/integration.rs` – panel multimedia de Windows, teclas multimedia y barra de tareas.
- `src/prefs.rs` – ventana de preferencias.
- `shaders/` – shaders de Anime4K (licencia MIT), incluidos dentro del .exe.
- `src/trace.rs` – medición de tiempos de arranque (solo con FOXY_TRACE).
- `src/tools.rs` – descarga y actualización de yt-dlp y Deno.
- `src/thumbs.rs` – miniaturas de la barra de búsqueda (segundo mpv sin ventana).
- `src/menu.rs` – menús nativos de Windows en modo oscuro.
- `src/files.rs` – archivo siguiente/anterior y formato de tiempo.
