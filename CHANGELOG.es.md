# Novedades

Lo que cambió en cada versión de CutStream, en español. CHANGELOG.md tiene lo mismo en inglés, con las mismas secciones (`## v1.2.3 · 2027-01-10` o `## Unreleased`).

## Unreleased

- **Línea de comandos:** `cutstream clip <enlace o archivo>` ejecuta todo el flujo sin ventana —descargar, transcribir, elegir y renderizar— e imprime los clips en JSON, para scripts y agentes. También se compila y funciona en Linux (`cargo build --release --no-default-features`); ahí las herramientas que usa vienen de tu PATH. La selección gratuita es la predeterminada; `--picker local` y `--picker cloud` (la clave en una variable de entorno) funcionan como en la app.
- **Facecam y seguimiento en la línea de comandos:** `--cam auto` detecta la facecam, `--pin-cam` guarda su cuadro en un perfil (`--cam-profile`, uno por posición de la webcam) para reutilizarlo en ejecuciones siguientes sin `--cam`, y `--tracker template|ai|face` mueve el recorte para seguir un cuadro objetivo o una cara. La detección y el seguimiento con IA/cara se compilan con `--features ai-tracker`; el seguidor por plantilla funciona en cualquier compilación.

## v1.0.7 · 2026-12-13

- **Novedades:** una nueva pestaña en Ajustes muestra lo que cambió en cada versión, con su fecha, en español o en inglés.
- Las notas de cada versión en GitHub están en español y en inglés.

## v1.0.6 · 2026-12-13

- **Clips más nítidos:** el video de cada clip ahora se descarga hasta en 1440p (antes 1080p), así los diseños que recortan una parte del stream y la agrandan conservan más detalle.
- **Calidad de los clips:** en Ajustes → Rendimiento → Motores → Calidad de los clips eliges Estándar (como antes, la más rápida), Alta o Máxima. Más calidad conserva más detalle en movimiento rápido y escenas oscuras, con archivos más grandes. En tarjetas NVIDIA, Alta y Máxima también usan las opciones de mejor calidad de NVENC.
- **Cierres fluidos:** un clip con un video de cierre al final siempre salía a 30 fps. Ahora conserva la tasa de cuadros más alta de los dos, así el gameplay a 60 fps se queda en 60.
- Un mensaje más claro cuando falla la búsqueda de actualizaciones.

## v1.0.5 · 2026-12-11

- **Seguir a un personaje o una cara:** en Revisión → Seguir a un personaje, el recorte sigue a un personaje alrededor del que dibujas un cuadro, o a la persona en una cámara a pantalla completa (Seguir cara). Los movimientos son suaves y se conservan los puntos que pones a mano. Se suma un seguidor con IA opcional (NanoTrack) al rápido.
- **Encontrar la facecam:** el editor de diseño encuentra la facecam solo y ajusta el diseño a su alrededor. Funciona con varias cámaras, y Deshacer regresa el cuadro.
- **Diseño por clip:** cada clip puede tener su propio diseño y su propio cuadro de recorte del gameplay.
- **Palabras clave:** las palabras que hacen el momento se quedan con su propio color y tamaño en los subtítulos. Se eligen por los gritos y las palabras de reacción, por la IA si tienes una configurada, o por ti en Revisión.
- **Emoji** en subtítulos, ganchos y llamados a la acción ahora se dibujan en vez de salir como cuadros.
- **Gancho:** texto del gancho personalizado por clip, y el gancho se traduce junto con los subtítulos.
- **Extras al exportar:** imagen de portada (JPEG), una barra de progreso abajo, una marca de agua en la esquina, audio normalizado a -14 LUFS y opciones por clip para ocultar subtítulos o acortar pausas.
- **Revisión:** vista previa 9:16 en vivo, un detalle del clip más claro, una sección "Tus clips" con los clips terminados, Deshacer después de Todos / Top 5 / Ninguno, volver a transcribir un clip y mejor soporte para teclado y lectores de pantalla.
- **Canales y nuevos clips:** un botón para actualizar los últimos streams, miniaturas de los VOD de Twitch, tarjetas de canal más compactas y miniaturas de los archivos locales.
- Animaciones mientras trabaja un proceso. En Windows, la transcripción en vivo se ve en el modo de depuración.
- **Corregido:** en macOS, los videos de los clips desde un enlace no se podían reproducir ni renderizar ("certificate verify failed").
- **Corregido:** las transcripciones de trabajos anteriores se limpian de líneas repetidas al abrirlas.
- Las versiones de desarrollo ya no ofrecen actualizaciones de CutStream.

## v1.0.4 · 2026-12-10

- Correcciones en Revisión.
- Zonas seguras que se parecen más a las de las apps.
- Nuevos diseños de llamado a la acción, incluido un cierre a pantalla completa.

## v1.0.3 · 2026-12-10

- **Texto para publicar:** Revisión escribe un título, una descripción y hashtags para cada clip, listos para copiar al publicar.
- **Gancho:** el título del clip sobre sus primeros segundos, con estilo de recuadro o contorno y entradas.
- **Llamado a la acción:** nuevos estilos (vidrio, neón, insignia) y entradas (aparecer, deslizar, desvanecer), hasta tres plataformas apiladas, una salida opcional y ajustes guardados.
- **Subtítulos:** las palabras pueden aparecer una por una mientras se dicen.
- **Mis clips:** todos los clips renderizados en un solo lugar, con búsqueda, filtros, aviso de los desactualizados y Volver a renderizar (un clip o todos).
- **Zonas seguras:** la vista previa de Estilo sombrea dónde TikTok, Reels y Shorts ponen sus botones y textos.
- **Español:** toda la app, sus mensajes y el instalador de Windows están en español.
- **Actualizaciones dentro de la app:** CutStream ofrece las versiones nuevas por sí mismo.
- **Notificaciones** cuando terminan los pasos largos, y un archivo de registro con Copiar info de depuración para reportar errores.
- **Windows:** los programas auxiliares se cierran con CutStream, el instalador puede instalar para todos o solo para ti, y las descargas de clips rechazadas se explican y se reintentan.

## v1.0.2 · 2026-12-10

- Cada versión trae instaladores para Windows y macOS.
- El tiempo restante baja cada segundo.

## v1.0.1 · 2026-12-09

- Instalador de Windows con la imagen y el ícono de CutStream.
- Los títulos de stream con acentos se ven bien en Windows. Barras de desplazamiento oscuras, y Windows usa la tarjeta gráfica para la IA.

## v0.1.0 · 2026-12-09

Primera versión. Pega el enlace de un stream o elige un video local, y CutStream:

- descarga solo el audio y lo transcribe en tu computadora (en cualquier idioma),
- encuentra los mejores momentos gratis, o con una IA local o en la nube,
- te deja revisar, recortar y agregar clips,
- renderiza clips verticales de 1080×1920 con subtítulos integrados palabra por palabra en cualquier fuente de Google, traducidos si quieres, y con una llamado a la acción.

FFmpeg, yt-dlp, whisper.cpp y llama.cpp vienen incluidos.
